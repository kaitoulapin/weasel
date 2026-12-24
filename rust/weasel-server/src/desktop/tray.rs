use std::{
    path::PathBuf,
    sync::{Mutex, MutexGuard},
};
use weasel_platform::tray::TrayTarget;

#[cfg(feature = "desktop-host")]
use {
    super::menu::{self, Command},
    std::{
        cell::RefCell,
        ffi::OsString,
        io,
        os::windows::ffi::{OsStrExt, OsStringExt},
        path::Path,
        sync::{Arc, OnceLock, Weak},
    },
    tray_icon::{
        Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
        menu::MenuEvent,
    },
    uuid::Uuid,
    weasel_core::{NativeMessage, icon_ids},
    weasel_platform::tray::balloon,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Snapshot {
    visible: bool,
    disabled: bool,
    ascii: bool,
    chinese_icon: PathBuf,
    ascii_icon: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Display {
    Hidden,
    Chinese(PathBuf),
    Ascii(PathBuf),
    Maintenance,
}

impl Snapshot {
    fn display(&self) -> Display {
        if self.disabled {
            Display::Maintenance
        } else if !self.visible {
            Display::Hidden
        } else if self.ascii {
            Display::Ascii(self.ascii_icon.clone())
        } else {
            Display::Chinese(self.chinese_icon.clone())
        }
    }
}

struct Pending {
    target: Option<(TrayTarget, u32)>,
    enabled: bool,
    delayed: bool,
    ready: bool,
    latest: Option<Snapshot>,
}

impl Default for Pending {
    fn default() -> Self {
        Self {
            target: None,
            enabled: true,
            delayed: false,
            ready: false,
            latest: None,
        }
    }
}

/// Thread-safe mailbox; pipe workers copy state only. Shell calls are never
/// performed while the dispatch gate or this lock is held.
#[derive(Default)]
pub(super) struct TrayMailbox(Mutex<Pending>);

impl TrayMailbox {
    fn lock(&self) -> MutexGuard<'_, Pending> {
        self.0.lock().unwrap_or_else(|error| error.into_inner())
    }

    pub(super) fn bind(&self, hwnd: isize, message: u32) {
        self.lock().target = Some((TrayTarget::new(hwnd), message));
    }

    #[cfg(feature = "desktop-host")]
    pub(super) fn submit(
        &self,
        visible: bool,
        disabled: bool,
        ascii: bool,
        chinese_icon: &[u16],
        ascii_icon: &[u16],
        delayed: bool,
    ) {
        self.publish(
            Snapshot {
                visible,
                disabled,
                ascii,
                chinese_icon: OsString::from_wide(chinese_icon).into(),
                ascii_icon: OsString::from_wide(ascii_icon).into(),
            },
            delayed,
            |target, message, delay| target.refresh(message, delay),
        );
    }

    fn publish(
        &self,
        snapshot: Snapshot,
        delayed: bool,
        post: impl FnOnce(TrayTarget, u32, bool) -> bool,
    ) {
        let mut state = self.lock();
        if !state.enabled {
            return;
        }
        let needs_post = state.latest.is_none() || (state.delayed && !delayed);
        state.latest = Some(snapshot);
        if !needs_post {
            return;
        }
        state.delayed = delayed;
        if let Some((target, message)) = state.target
            && !post(target, message, delayed)
        {
            state.latest = None;
        }
    }

    pub(super) fn mark_ready(&self) {
        self.lock().ready = true;
    }

    fn take(&self) -> Option<Snapshot> {
        let mut state = self.lock();
        if !std::mem::take(&mut state.ready) {
            return None;
        }
        state.latest.take()
    }

    #[cfg(feature = "desktop-host")]
    fn retry(&self) {
        let state = self.lock();
        if state.latest.is_some()
            && let Some((target, message)) = state.target
        {
            target.refresh(message, true);
        }
    }

    pub(super) fn disable(&self) {
        let mut state = self.lock();
        state.enabled = false;
        state.latest = None;
        state.ready = false;
        state.target = None;
    }
}

#[cfg(feature = "desktop-host")]
struct Inner {
    icon: TrayIcon,
    displayed: Option<Display>,
    visible: bool,
    maintenance_notified: bool,
    guid: u128,
    install_dir: PathBuf,
}

/// UI-thread-affine native tray object, independently owned from the mailbox.
/// No Send/Sync implementation: tray-icon and muda retain their own RAII types.
#[cfg(feature = "desktop-host")]
pub(super) struct TrayUi {
    inner: RefCell<Inner>,
    _event_target: Arc<TrayTarget>,
}

#[cfg(feature = "desktop-host")]
fn guid_for(path: &Path) -> u128 {
    // Unsigned Windows executables bind a GUID to their path. Derive a stable
    // identity per installation rather than using a process-local random ID.
    let bytes: Vec<u8> = path
        .as_os_str()
        .encode_wide()
        .flat_map(u16::to_le_bytes)
        .collect();
    Uuid::new_v5(&Uuid::NAMESPACE_URL, &bytes).as_u128()
}

#[cfg(feature = "desktop-host")]
static ROUTER: OnceLock<Mutex<Weak<TrayTarget>>> = OnceLock::new();

#[cfg(feature = "desktop-host")]
fn post_command(command: Command) {
    let target = ROUTER
        .get()
        .and_then(|router| router.lock().unwrap_or_else(|e| e.into_inner()).upgrade());
    if let Some(target) = target {
        target.command(command as u16);
    }
}

#[cfg(feature = "desktop-host")]
fn route_events(target: &Arc<TrayTarget>) {
    let router = ROUTER.get_or_init(|| {
        TrayIconEvent::set_event_handler(Some(|event| match event {
            TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } => post_command(Command::Settings),
            TrayIconEvent::Click {
                button: MouseButton::Right,
                button_state: MouseButtonState::Up,
                ..
            } => post_command(Command::ShowMenu),
            _ => {}
        }));
        MenuEvent::set_event_handler(Some(Arc::new(|event: MenuEvent| {
            if let Some(command) = Command::from_menu_id(event.id.as_ref()) {
                post_command(command);
            }
        })));
        Mutex::new(Weak::new())
    });
    *router.lock().unwrap_or_else(|e| e.into_inner()) = Arc::downgrade(target);
}

#[cfg(feature = "desktop-host")]
impl TrayUi {
    pub(super) fn new(hwnd: isize, initially_visible: bool) -> io::Result<Self> {
        let executable = std::env::current_exe()?;
        let install_dir = executable
            .parent()
            .ok_or_else(|| io::Error::other("missing executable directory"))?
            .to_path_buf();
        let guid = guid_for(&executable);
        let icon = TrayIconBuilder::new()
            .with_icon(Icon::from_resource(icon_ids::ZH, None).map_err(io::Error::other)?)
            .with_tooltip(menu::ime_name())
            .with_guid(guid)
            .with_menu_on_left_click(false)
            .with_menu_on_right_click(false)
            .build()
            .map_err(io::Error::other)?;
        icon.set_visible(initially_visible)
            .map_err(io::Error::other)?;
        let event_target = Arc::new(TrayTarget::new(hwnd));
        route_events(&event_target);
        Ok(Self {
            inner: RefCell::new(Inner {
                icon,
                displayed: None,
                visible: initially_visible,
                maintenance_notified: false,
                guid,
                install_dir,
            }),
            _event_target: event_target,
        })
    }

    pub(super) fn apply(&self, mailbox: &TrayMailbox) {
        let Ok(mut inner) = self.inner.try_borrow_mut() else {
            // A nested sent message can arrive during Shell_NotifyIcon. Keep
            // the latest snapshot for another timer rather than re-entering.
            mailbox.retry();
            return;
        };
        if let Some(snapshot) = mailbox.take()
            && let Err(error) = inner.refresh(snapshot.display())
        {
            weasel_platform::desktop::log(&format!("tray refresh: {error}"));
        }
    }

    pub(super) fn show_menu(&self) {
        let Ok(inner) = self.inner.try_borrow_mut() else {
            return;
        };
        // Read locale and availability each time, as the original RC menu did.
        match menu::build(&inner.install_dir) {
            Ok(menu) => {
                inner.icon.set_menu(Some(Box::new(menu)));
                inner.icon.show_menu();
            }
            Err(error) => weasel_platform::desktop::log(&format!("tray menu: {error}")),
        }
    }
}

#[cfg(feature = "desktop-host")]
impl Inner {
    fn refresh(&mut self, display: Display) -> io::Result<()> {
        let visible = display != Display::Hidden;
        if visible && self.displayed.as_ref() != Some(&display) {
            let (path, fallback) = match &display {
                Display::Chinese(path) => (Some(path), icon_ids::ZH),
                Display::Ascii(path) => (Some(path), icon_ids::EN),
                Display::Maintenance => (None, icon_ids::RELOAD),
                Display::Hidden => unreachable!(),
            };
            let icon = path
                .filter(|path| !path.as_os_str().is_empty())
                .and_then(|path| Icon::from_path(path, None).ok())
                .map_or_else(|| Icon::from_resource(fallback, None), Ok)
                .map_err(io::Error::other)?;
            self.icon.set_icon(Some(icon)).map_err(io::Error::other)?;
        }
        if visible != self.visible {
            self.icon.set_visible(visible).map_err(io::Error::other)?;
            self.visible = visible;
        }
        let maintenance = display == Display::Maintenance;
        let notify = maintenance && !self.maintenance_notified;
        self.maintenance_notified = maintenance;
        self.displayed = Some(display);
        if notify {
            balloon(
                self.icon.window_handle() as isize,
                self.guid,
                menu::ime_name(),
                &menu::text(menu::language(), NativeMessage::Maintenance),
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maintenance_overrides_visibility_and_ascii() {
        let mut state = Snapshot::default();
        assert_eq!(state.display(), Display::Hidden);
        state.disabled = true;
        state.ascii = true;
        assert_eq!(state.display(), Display::Maintenance);
        state.disabled = false;
        state.visible = true;
        state.ascii_icon = "custom.ico".into();
        assert_eq!(state.display(), Display::Ascii("custom.ico".into()));
        state.ascii = false;
        assert_eq!(state.display(), Display::Chinese(PathBuf::new()));
    }

    #[test]
    fn mailbox_coalesces_and_immediate_refresh_supersedes_delayed() {
        let mailbox = TrayMailbox::default();
        mailbox.bind(0, 0x8100);
        let mut posts = Vec::new();
        let mut publish = |visible, delayed| {
            mailbox.publish(
                Snapshot {
                    visible,
                    ..Default::default()
                },
                delayed,
                |_, _, delay| {
                    posts.push(delay);
                    true
                },
            );
        };
        publish(false, true);
        publish(true, true);
        publish(false, false);
        publish(true, true);
        assert_eq!(posts, [true, false]);
        mailbox.mark_ready();
        assert!(mailbox.take().unwrap().visible);
        mailbox.disable();
        mailbox.publish(Snapshot::default(), false, |_, _, _| {
            panic!("disabled mailbox posted")
        });
        assert!(mailbox.take().is_none());
    }

    #[test]
    fn failed_post_does_not_leave_a_pending_snapshot() {
        let mailbox = TrayMailbox::default();
        mailbox.bind(0, 0x8100);
        mailbox.publish(Snapshot::default(), false, |_, _, _| false);
        mailbox.mark_ready();
        assert!(mailbox.take().is_none());
    }
}
