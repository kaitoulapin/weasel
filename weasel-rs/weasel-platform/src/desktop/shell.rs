use crate::process::Sta;
use std::{io, os::windows::ffi::OsStrExt, path::Path};
use windows_sys::Win32::UI::{
    Shell::{SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW},
    WindowsAndMessaging::SW_SHOWNORMAL,
};
use windows_sys::w;

pub fn open_directory(path: &Path) -> io::Result<()> {
    open(path, w!("explore"))
}

pub fn open_url(url: &str) -> io::Result<()> {
    open(Path::new(url), w!("open"))
}

fn open(path: &Path, verb: *const u16) -> io::Result<()> {
    // Shell extensions may require STA. Balance the initialization even on error.
    let _sta = Sta::new()
        .map_err(|status| io::Error::other(format!("Could not initialize COM: 0x{status:08X}")))?;
    let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    if path[..path.len() - 1].contains(&0) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut info = SHELLEXECUTEINFOW {
        cbSize: u32::try_from(std::mem::size_of::<SHELLEXECUTEINFOW>())
            .expect("Shell structure fits DWORD"),
        fMask: SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC,
        lpVerb: verb,
        lpFile: path.as_ptr(),
        nShow: SW_SHOWNORMAL,
        ..Default::default()
    };
    // SAFETY: the structure is initialized and its UTF-16 inputs remain live.
    // No process handle is requested; the shell owns the Explorer window.
    if unsafe { ShellExecuteExW(&mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
