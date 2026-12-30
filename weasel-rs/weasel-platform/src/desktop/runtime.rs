use crate::registry::CurrentUserKey;
use std::{io, path::PathBuf};
use windows_sys::Win32::{
    Globalization::{SetThreadLocale, SetThreadUILanguage},
    System::{Diagnostics::Debug::OutputDebugStringW, Recovery::RegisterApplicationRestart},
    UI::{
        Controls::{ICC_BAR_CLASSES, INITCOMMONCONTROLSEX, InitCommonControlsEx},
        Input::Ime::ImmDisableIME,
    },
};

pub fn initialize(language: u16) {
    // SAFETY: locale values are scalar; current process/thread only.
    // The manifest already supplies the legacy per-monitor DPI setting.
    unsafe {
        SetThreadUILanguage(language);
        SetThreadLocale(u32::from(language));
        ImmDisableIME(u32::MAX);
        if InitCommonControlsEx(&INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_BAR_CLASSES,
        }) == 0
        {
            log("common controls initialization failed");
        }
    }
}

pub fn register_restart() {
    // SAFETY: null command line means use the normal restart arguments.
    unsafe { RegisterApplicationRestart(std::ptr::null(), 0) };
}

pub fn log(message: &str) {
    #[cfg(feature = "logging")]
    crate::logging::event("server", message);
    debug_log(message);
}

pub(crate) fn debug_log(message: &str) {
    let text: Vec<u16> = format!("[weasel-server] {message}\n")
        .encode_utf16()
        .chain([0])
        .collect();
    // SAFETY: terminated UTF-16 text lives throughout the call.
    unsafe { OutputDebugStringW(text.as_ptr()) };
}

pub fn program_dir() -> io::Result<PathBuf> {
    std::env::current_exe()?
        .parent()
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::other("missing executable directory"))
}

pub fn user_dir() -> io::Result<PathBuf> {
    if let Ok(Some(path)) = CurrentUserKey::new(r"Software\Rime\Weasel")?.read_os("RimeUserDir")
        && !path.is_empty()
    {
        return Ok(path.into());
    }
    Ok(PathBuf::from(std::env::var_os("APPDATA").ok_or(io::ErrorKind::NotFound)?).join("Rime"))
}

pub fn log_dir() -> io::Result<PathBuf> {
    Ok(PathBuf::from(std::env::var_os("TEMP").ok_or(io::ErrorKind::NotFound)?).join("rime.weasel"))
}

pub fn ime_display_name() -> &'static str {
    match crate::system::user_ui_language() {
        0x0404 | 0x0804 | 0x0c04 | 0x1004 | 0x1404 => "小狼毫",
        _ => "Weasel",
    }
}

/// Use a private CRT locale instead of mutating the process-global locale.
/// This preserves the native single-wchar folding semantics.
pub fn normalize_client_app(units: &[u16]) -> std::ffi::CString {
    use std::ffi::{c_char, c_int, c_void};
    unsafe extern "C" {
        fn _create_locale(category: c_int, locale: *const c_char) -> *mut c_void;
        fn _free_locale(locale: *mut c_void);
        fn _towlower_l(value: u16, locale: *mut c_void) -> u16;
    }
    struct Locale(std::ptr::NonNull<c_void>);
    impl Drop for Locale {
        fn drop(&mut self) {
            // SAFETY: this owns a locale created by _create_locale.
            unsafe { _free_locale(self.0.as_ptr()) }
        }
    }
    // SAFETY: the nul-terminated empty locale name selects the user locale.
    let locale = std::ptr::NonNull::new(unsafe { _create_locale(0, c"".as_ptr()) }).map(Locale);
    let folded: Vec<_> = units
        .iter()
        .copied()
        .take_while(|&u| u != 0)
        .map(|unit| {
            locale.as_ref().map_or_else(
                || {
                    if (u16::from(b'A')..=u16::from(b'Z')).contains(&unit) {
                        unit + 32
                    } else {
                        unit
                    }
                },
                // SAFETY: the private locale is live for the call.
                |locale| unsafe { _towlower_l(unit, locale.0.as_ptr()) },
            )
        })
        .collect();
    std::ffi::CString::new(String::from_utf16_lossy(&folded)).unwrap_or_default()
}
