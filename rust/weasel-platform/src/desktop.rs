use crate::registry::CurrentUserKey;
use std::{io, path::PathBuf};
use windows_sys::{
    Win32::{
        Globalization::{SetThreadLocale, SetThreadUILanguage},
        System::{
            Diagnostics::Debug::OutputDebugStringW,
            LibraryLoader::{FindResourceW, LoadResource, LockResource, SizeofResource},
            Recovery::RegisterApplicationRestart,
        },
        UI::{
            Controls::{ICC_BAR_CLASSES, INITCOMMONCONTROLSEX, InitCommonControlsEx},
            Input::Ime::ImmDisableIME,
        },
    },
    w,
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

/// Copy the versioned feed from the existing executable APPCAST resource.
/// WinSparkle's automatic feed still uses the same RC metadata.
pub fn appcast(testing: bool) -> io::Result<Vec<u8>> {
    let name = if testing {
        w!("TestingManualUpdateFeedURL")
    } else {
        w!("ManualUpdateFeedURL")
    };
    // SAFETY: fixed resource names; the null module selects the current exe.
    let resource = unsafe { FindResourceW(std::ptr::null_mut(), name, w!("APPCAST")) };
    if resource.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the resource belongs to the process image.
    let loaded = unsafe { LoadResource(std::ptr::null_mut(), resource) };
    if loaded.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the resource remains mapped for the life of the image.
    let pointer = unsafe { LockResource(loaded) };
    // SAFETY: resource belongs to the current executable.
    let size = unsafe { SizeofResource(std::ptr::null_mut(), resource) } as usize;
    if pointer.is_null() || size == 0 || size > isize::MAX as usize {
        return Err(io::Error::other("invalid APPCAST resource"));
    }
    // SAFETY: LockResource returns exactly SizeofResource readable bytes.
    let bytes = unsafe { std::slice::from_raw_parts(pointer.cast::<u8>(), size) };
    Ok(bytes.strip_suffix(&[0]).unwrap_or(bytes).to_vec())
}
