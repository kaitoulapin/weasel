//! System palette access and WinRT event lifetime shared by Settings and Server.
use std::{
    marker::PhantomData,
    rc::Rc,
    sync::{Arc, Mutex},
};
use windows::{
    Foundation::TypedEventHandler,
    UI::ViewManagement::{UIColorType, UISettings},
    Win32::System::WinRT::{
        RO_INIT_SINGLETHREADED, RoActivateInstance, RoInitialize, RoUninitialize,
    },
    core::{HSTRING, IInspectable, Interface},
};
use windows_sys::Win32::{
    Graphics::Gdi::{COLOR_HIGHLIGHT, COLOR_WINDOW, COLOR_WINDOWTEXT, GetSysColor},
    UI::WindowsAndMessaging::PostMessageW,
};

pub type Palette = [u32; 9];

struct Apartment(PhantomData<Rc<()>>);
impl Apartment {
    fn new() -> Option<Self> {
        // SAFETY: this thread balances successful initialization on drop.
        unsafe { RoInitialize(RO_INIT_SINGLETHREADED) }.ok()?;
        Some(Self(PhantomData))
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: successful initialization on the same thread.
        unsafe { RoUninitialize() };
    }
}

fn open_settings() -> Option<UISettings> {
    // An STA may be torn down and recreated by a native caller. Do not keep
    // the generated UISettings activation factory across apartment lifetimes.
    // SAFETY: the caller initializes WinRT (or already has a COM apartment);
    // the class ID is an owned, valid HSTRING and failure is handled.
    unsafe { RoActivateInstance(&HSTRING::from("Windows.UI.ViewManagement.UISettings")) }
        .ok()?
        .cast()
        .ok()
}

fn read(settings: Option<&UISettings>) -> Palette {
    let kinds = [
        UIColorType::Accent,
        UIColorType::AccentLight1,
        UIColorType::AccentLight2,
        UIColorType::AccentLight3,
        UIColorType::AccentDark1,
        UIColorType::AccentDark2,
        UIColorType::AccentDark3,
        UIColorType::Foreground,
        UIColorType::Background,
    ];
    std::array::from_fn(|i| {
        settings
            .and_then(|s| s.GetColorValue(kinds[i]).ok())
            .map_or_else(
                || {
                    // SAFETY: system color query does not borrow any application object.
                    0xff000000
                        | unsafe {
                            GetSysColor(match i {
                                7 => COLOR_WINDOWTEXT,
                                8 => COLOR_WINDOW,
                                _ => COLOR_HIGHLIGHT,
                            })
                        }
                },
                |c| u32::from_le_bytes([c.R, c.G, c.B, c.A]),
            )
    })
}

pub fn system_palette() -> Palette {
    let _apartment = Apartment::new();
    read(open_settings().as_ref())
}

/// WinRT may notify on a worker thread; only post a value message, never
/// access rendering or engine state. Drop disables posting before revoking.
pub struct Observer {
    settings: Option<UISettings>,
    cookie: Option<i64>,
    target: Arc<Mutex<Option<isize>>>,
    _apartment: Option<Apartment>,
}

impl Observer {
    /// The caller must disable or drop the observer before its window is destroyed.
    pub fn new(hwnd: isize, message: u32) -> Self {
        let apartment = Apartment::new();
        let settings = open_settings();
        let target = Arc::new(Mutex::new(Some(hwnd)));
        let cookie = settings.as_ref().and_then(|settings| {
            let target = target.clone();
            let handler = TypedEventHandler::<UISettings, IInspectable>::new(move |_, _| {
                let window = target.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(hwnd) = *window {
                    // SAFETY: this is a numeric borrowed HWND; the mutex
                    // synchronizes posting with owner-thread revocation.
                    unsafe { PostMessageW(hwnd as _, message, 0, 0) };
                }
                Ok(())
            });
            settings.ColorValuesChanged(&handler).ok()
        });
        Self {
            settings,
            cookie,
            target,
            _apartment: apartment,
        }
    }

    /// Stop delivery immediately, even while a palette query retains the observer.
    pub fn disable(&self) {
        *self.target.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    pub fn palette(&self) -> Palette {
        read(self.settings.as_ref())
    }
}
impl Drop for Observer {
    fn drop(&mut self) {
        self.disable();
        if let (Some(settings), Some(cookie)) = (&self.settings, self.cookie.take()) {
            let _ = settings.RemoveColorValuesChanged(cookie);
        }
    }
}
