//! Service message policy on the owner thread. The platform crate owns HWND
//! registration, dispatch, timer operations and destruction.
use std::{cell::RefCell, io, rc::Rc};
use weasel_platform::system::theme::{Observer, Palette, system_palette};
use weasel_platform::window::owned::{
    Background, Context, Cursor, Handler, OwnedWindow, WindowSpec,
};
use windows_sys::Win32::{
    Foundation::{LPARAM, LRESULT, WPARAM},
    UI::WindowsAndMessaging::{
        CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, WM_CLOSE, WM_COMMAND, WM_CREATE,
        WM_DESTROY, WM_DWMCOLORIZATIONCOLORCHANGED, WM_ENDSESSION, WM_QUERYENDSESSION, WM_QUIT,
        WM_SETTINGCHANGE, WM_SYSCOLORCHANGE, WM_TIMER, WS_DISABLED, WS_EX_TRANSPARENT,
    },
};

const COLOR_TIMER: usize = 1;
const TRAY_TIMER: usize = 2;
pub(crate) const UPDATE_TIMER: usize = 3;
const COLOR_RETRY_MS: u32 = 30;
const TRAY_DELAY_MS: u32 = 100;

pub(crate) trait Effects {
    fn created(&self, hwnd: isize, palette: Palette) -> bool;
    fn destroyed(&self);
    fn closed(&self);
    fn end_session(&self);
    fn try_effect<T>(&self, run: impl FnOnce() -> T) -> Option<T>;
    fn refresh_theme(&self, palette: Palette) -> bool;
    fn command(&self, wparam: usize, lparam: isize) -> bool;
    fn refresh_tray(&self);
}

pub(crate) struct ServiceHost<E> {
    effects: E,
    notify: u32,
    ascii_commands: [u32; 2],
    theme: RefCell<Option<Rc<Observer>>>,
}

impl<E: Effects + 'static> ServiceHost<E> {
    pub(crate) fn create(
        class: &str,
        notify: u32,
        ascii_commands: [u32; 2],
        effects: E,
    ) -> io::Result<OwnedWindow<Self>> {
        // Not a message-only HWND: existing clients find this class/title,
        // and Windows broadcasts power/session/theme messages to top levels.
        OwnedWindow::create(
            WindowSpec {
                class,
                title: Some(class),
                class_style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
                cursor: Cursor::Arrow,
                background: Background::SystemWindow,
                ex_style: WS_EX_TRANSPARENT,
                style: WS_DISABLED,
                x: CW_USEDEFAULT,
                y: CW_USEDEFAULT,
                width: CW_USEDEFAULT,
                height: CW_USEDEFAULT,
            },
            Self {
                effects,
                notify,
                ascii_commands,
                theme: RefCell::new(None),
            },
        )
    }

    fn stop_theme(&self) {
        // Remove the owner before calling WinRT. Reentrant destruction or a
        // palette query can hold an Rc, but must never post to a stale HWND.
        if let Some(observer) = self.theme.replace(None) {
            observer.disable();
        }
    }

    fn color_changed(&self, window: &Context<Self>) {
        let result = self.effects.try_effect(|| {
            let observer = self.theme.borrow().clone();
            // Do not keep a RefCell borrow across a reentrant COM call.
            let palette = observer
                .as_ref()
                .map_or_else(system_palette, |observer| observer.palette());
            if !window.hwnd().is_null() && !window.closing() {
                self.effects.refresh_theme(palette)
            } else {
                true
            }
        });
        match result {
            None | Some(false) => {
                window.set_timer(COLOR_TIMER, COLOR_RETRY_MS);
            }
            Some(true) => window.kill_timer(COLOR_TIMER),
        }
    }
}

impl<E: Effects + 'static> Handler for ServiceHost<E> {
    fn closed(&self) {
        self.stop_theme();
        self.effects.closed();
    }

    fn message(
        &self,
        window: &Context<Self>,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> Option<LRESULT> {
        match message {
            WM_CREATE => {
                let hwnd = window.hwnd();
                let observer = Rc::new(Observer::new(hwnd as isize, self.notify + 1));
                let palette = observer.palette();
                if window.hwnd() != hwnd || window.closing() {
                    return Some(-1);
                }
                self.theme.replace(Some(observer));
                Some(if self.effects.created(hwnd as isize, palette) {
                    0
                } else {
                    -1
                })
            }
            WM_DESTROY => {
                window.kill_timer(COLOR_TIMER);
                window.kill_timer(TRAY_TIMER);
                window.kill_timer(UPDATE_TIMER);
                self.stop_theme();
                self.effects.destroyed();
                None
            }
            WM_CLOSE => {
                window.post(WM_QUIT, 0, 0);
                Some(0)
            }
            WM_QUERYENDSESSION => Some(1),
            WM_ENDSESSION => {
                if wparam != 0 {
                    self.effects.end_session();
                }
                Some(0)
            }
            WM_TIMER if wparam == TRAY_TIMER => {
                window.kill_timer(TRAY_TIMER);
                self.effects.refresh_tray();
                Some(0)
            }
            // The desktop checks the monotonic deadline after dispatch.
            // Do not kill a newer timer on receipt of a stale WM_TIMER.
            WM_TIMER if wparam == UPDATE_TIMER => Some(0),
            WM_TIMER if wparam == COLOR_TIMER => {
                self.color_changed(window);
                Some(0)
            }
            WM_DWMCOLORIZATIONCOLORCHANGED | WM_SETTINGCHANGE | WM_SYSCOLORCHANGE => {
                self.color_changed(window);
                Some(0)
            }
            WM_COMMAND => {
                let command = || self.effects.command(wparam, lparam);
                let result = if self.ascii_commands.contains(&((wparam & 0xffff) as u32)) {
                    self.effects.try_effect(command)
                } else {
                    Some(command())
                };
                match result {
                    None => {
                        window.post(WM_COMMAND, wparam, lparam);
                        Some(0)
                    }
                    Some(true) => Some(0),
                    Some(false) => None,
                }
            }
            message if message == self.notify + 1 => {
                self.color_changed(window);
                Some(0)
            }
            message if message == self.notify => {
                // Never hold the dispatcher gate during Shell_NotifyIcon.
                if wparam != 0 {
                    window.set_timer(TRAY_TIMER, TRAY_DELAY_MS);
                } else {
                    window.kill_timer(TRAY_TIMER);
                    self.effects.refresh_tray();
                }
                Some(0)
            }
            _ => None,
        }
    }
}
