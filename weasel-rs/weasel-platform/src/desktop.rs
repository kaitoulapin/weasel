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
