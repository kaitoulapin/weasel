use std::{
    path::PathBuf,
    sync::{Mutex, MutexGuard},
};
use weasel_platform::tray::TrayTarget;

#[cfg(feature = "desktop-host")]
use {
    super::{
        menu::{self, Command},
        update_feedback::UpdateFeedback,
    },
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
    registration: Registration<TrayIcon>,
    guid: u128,
    install_dir: PathBuf,
}

/// The Shell registration exists only while the icon is meant to be visible.
/// Dropping it uses NIM_DELETE rather than the unreliable NIS_HIDDEN flag.
#[cfg(any(feature = "desktop-host", test))]
struct Registration<T> {
    active: Option<(Display, T)>,
}

#[cfg(any(feature = "desktop-host", test))]
impl<T> Registration<T> {
    fn new() -> Self {
        Self { active: None }
    }

    fn refresh<E>(
        &mut self,
        display: Display,
        create: impl FnOnce(&Display) -> Result<T, E>,
        update: impl FnOnce(&T, &Display) -> Result<(), E>,
    ) -> Result<bool, E> {
        if display == Display::Hidden {
            self.active = None;
            return Ok(false);
        }
        if let Some((previous, icon)) = &mut self.active {
            if *previous == display {
                return Ok(false);
            }
            update(icon, &display)?;
            let maintenance = display == Display::Maintenance;
            *previous = display;
            Ok(maintenance)
        } else {
            let icon = create(&display)?;
            let maintenance = display == Display::Maintenance;
            self.active = Some((display, icon));
            Ok(maintenance)
        }
    }

    fn icon(&self) -> Option<&T> {
        self.active.as_ref().map(|(_, icon)| icon)
    }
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
        let mut inner = Inner {
            registration: Registration::new(),
            guid,
            install_dir,
        };
        if initially_visible && let Err(error) = inner.refresh(Display::Chinese(PathBuf::new())) {
            // Keep the event target alive: a later snapshot can retry registration.
            weasel_platform::desktop::log(&format!("tray initialization: {error}"));
        }
        let event_target = Arc::new(TrayTarget::new(hwnd));
        route_events(&event_target);
        Ok(Self {
            inner: RefCell::new(inner),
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

    pub(super) fn notify(&self, message: NativeMessage) {
        let Ok(inner) = self.inner.try_borrow() else {
            return;
        };
        if let Some(icon) = inner.registration.icon()
            && let Err(error) = balloon(
                icon.window_handle() as isize,
                inner.guid,
                menu::ime_name(),
                &menu::text(menu::language(), message),
            )
        {
            weasel_platform::desktop::log(&format!("update notification: {error}"));
        }
    }

    pub(super) fn show_menu(&self, update: UpdateFeedback) {
        let Ok(inner) = self.inner.try_borrow_mut() else {
            return;
        };
        let Some(icon) = inner.registration.icon() else {
            return;
        };
        // Read locale and availability each time, as the original RC menu did.
        match menu::build(&inner.install_dir, update) {
            Ok(menu) => {
                icon.set_menu(Some(Box::new(menu)));
                icon.show_menu();
            }
            Err(error) => weasel_platform::desktop::log(&format!("tray menu: {error}")),
        }
    }
}

#[cfg(feature = "desktop-host")]
impl Inner {
    fn refresh(&mut self, display: Display) -> io::Result<()> {
        let guid = self.guid;
        let notify = self.registration.refresh(
            display,
            |display| {
                TrayIconBuilder::new()
                    .with_icon(display_icon(display)?)
                    .with_tooltip(menu::ime_name())
                    .with_guid(guid)
                    .with_menu_on_left_click(false)
                    .with_menu_on_right_click(false)
                    .build()
                    .map_err(io::Error::other)
            },
            |icon, display| {
                icon.set_icon(Some(display_icon(display)?))
                    .map_err(io::Error::other)
            },
        )?;
        if notify && let Some(icon) = self.registration.icon() {
            balloon(
                icon.window_handle() as isize,
                guid,
                menu::ime_name(),
                &menu::text(menu::language(), NativeMessage::Maintenance),
            )?;
        }
        Ok(())
    }
}

#[cfg(feature = "desktop-host")]
fn display_icon(display: &Display) -> io::Result<Icon> {
    let (path, fallback) = match display {
        Display::Chinese(path) => (Some(path), icon_ids::ZH),
        Display::Ascii(path) => (Some(path), icon_ids::EN),
        Display::Maintenance => (None, icon_ids::RELOAD),
        Display::Hidden => unreachable!("hidden tray has no icon"),
    };
    path.filter(|path| !path.as_os_str().is_empty())
        .and_then(|path| Icon::from_path(path, None).ok())
        .map_or_else(|| Icon::from_resource(fallback, None), Ok)
        .map_err(io::Error::other)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_registration_drops_the_icon_and_maintenance_recreates_it() {
        use std::{cell::Cell, rc::Rc};

        struct IconLease(Rc<Cell<usize>>);
        impl Drop for IconLease {
            fn drop(&mut self) {
                self.0.set(self.0.get() + 1);
            }
        }
        let drops = Rc::new(Cell::new(0));
        let created = Cell::new(0);
        let updated = Cell::new(0);
        let mut registration = Registration::new();
        let mut transition = |display| {
            registration
                .refresh::<()>(
                    display,
                    |_| {
                        created.set(created.get() + 1);
                        Ok(IconLease(drops.clone()))
                    },
                    |_, _| {
                        updated.set(updated.get() + 1);
                        Ok(())
                    },
                )
                .unwrap()
        };
        assert!(!transition(Display::Hidden));
        assert_eq!(created.get(), 0);
        assert!(transition(Display::Maintenance));
        assert!(!transition(Display::Maintenance));
        assert_eq!(created.get(), 1);
        assert!(!transition(Display::Hidden));
        assert_eq!(drops.get(), 1);
        assert!(!transition(Display::Hidden));
        assert_eq!(drops.get(), 1);
        assert!(!transition(Display::Chinese(PathBuf::new())));
        assert!(transition(Display::Maintenance));
        assert!(!transition(Display::Ascii(PathBuf::new())));
        assert_eq!(created.get(), 2);
        assert_eq!(updated.get(), 2);
        assert!(!transition(Display::Hidden));
        assert_eq!(drops.get(), 2);
        assert!(registration.icon().is_none());
    }

    #[test]
    fn registration_failures_do_not_cache_the_requested_display() {
        let mut registration = Registration::new();
        assert!(
            registration
                .refresh(
                    Display::Maintenance,
                    |_| Err::<(), _>("create"),
                    |_, _| Ok(())
                )
                .is_err()
        );
        assert!(registration.icon().is_none());
        assert!(
            registration
                .refresh(Display::Maintenance, |_| Ok::<_, &str>(()), |_, _| Ok(()))
                .unwrap()
        );
        assert!(
            registration
                .refresh(
                    Display::Chinese(PathBuf::new()),
                    |_| Ok(()),
                    |_, _| Err("update")
                )
                .is_err()
        );
        assert!(
            !registration
                .refresh(
                    Display::Maintenance,
                    |_| Ok::<_, &str>(()),
                    |_, _| panic!("cached state changed")
                )
                .unwrap()
        );
        assert!(
            !registration
                .refresh(
                    Display::Hidden,
                    |_| panic!("hidden created"),
                    |_, _| Ok::<_, &str>(())
                )
                .unwrap()
        );
        assert!(registration.icon().is_none());
    }

    #[test]
    #[ignore = "requires an interactive Windows Explorer notification area"]
    fn real_shell_registration_can_be_recreated() {
        use std::time::{SystemTime, UNIX_EPOCH};
        use tray_icon::{Icon, TrayIconBuilder};

        // Never use the installed server's GUID or resources.
        let guid = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
            ^ (u128::from(std::process::id()) << 96);
        let make_icon = |display: &Display| {
            let rgba = if *display == Display::Maintenance {
                [200, 140, 0, 255]
            } else {
                [0, 140, 200, 255]
            };
            Icon::from_rgba(rgba.repeat(16 * 16), 16, 16).unwrap()
        };
        let mut registration = Registration::new();
        for _ in 0..5 {
            for display in [
                Display::Hidden,
                Display::Maintenance,
                Display::Hidden,
                Display::Chinese(PathBuf::new()),
                Display::Maintenance,
                Display::Hidden,
            ] {
                let hidden = display == Display::Hidden;
                registration
                    .refresh(
                        display,
                        |display| {
                            TrayIconBuilder::new()
                                .with_icon(make_icon(display))
                                .with_guid(guid)
                                .with_tooltip("Rabbit IME isolated tray test")
                                .build()
                        },
                        |icon, display| icon.set_icon(Some(make_icon(display))),
                    )
                    .unwrap();
                assert_eq!(registration.icon().is_none(), hidden);
            }
        }
    }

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
