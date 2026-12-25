//! Windows elevation and process ownership; no process-wide environment mutation.
use super::{NativeExit, Privilege, terminated};
use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::WAIT_OBJECT_0,
    Security::{
        CheckTokenMembership, CreateWellKnownSid, SECURITY_MAX_SID_SIZE,
        WinBuiltinAdministratorsSid,
    },
    System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject},
    UI::{
        Shell::{SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
        WindowsAndMessaging::SW_SHOWNORMAL,
    },
};
use windows_sys::w;

pub(super) fn privilege() -> Privilege {
    let mut sid = [0u32; SECURITY_MAX_SID_SIZE as usize / size_of::<u32>()];
    let mut size = size_of_val(&sid) as u32;
    let mut member = 0;
    // SAFETY: aligned writable storage is sized for the maximum SID; the
    // resulting SID is live for CheckTokenMembership with the effective token.
    let success = unsafe {
        CreateWellKnownSid(
            WinBuiltinAdministratorsSid,
            null_mut(),
            sid.as_mut_ptr().cast(),
            &mut size,
        ) != 0
            && CheckTokenMembership(null_mut(), sid.as_mut_ptr().cast(), &mut member) != 0
    };
    match (success, member) {
        (true, 0) => Privilege::Standard,
        (true, _) => Privilege::Administrator,
        _ => Privilege::Unknown,
    }
}

pub(super) fn elevate(arguments: &str) -> Result<(), NativeExit> {
    let launch = || -> io::Result<i32> {
        let executable = terminated(std::env::current_exe()?.as_os_str())?;
        let parameters = terminated(arguments.as_ref())?;
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC | SEE_MASK_NOCLOSEPROCESS,
            lpVerb: w!("runas"),
            lpFile: executable.as_ptr(),
            lpParameters: parameters.as_ptr(),
            nShow: SW_SHOWNORMAL,
            ..Default::default()
        };
        // SAFETY: all strings and info live throughout the synchronous call.
        let launched = unsafe { ShellExecuteExW(&mut info) };
        if launched == 0 || info.hProcess.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: successful SEE_MASK_NOCLOSEPROCESS returns an owned handle.
        let child = unsafe { OwnedHandle::from_raw_handle(info.hProcess) };
        let mut code = 1;
        // SAFETY: the process handle and writable exit code remain live.
        if unsafe { WaitForSingleObject(child.as_raw_handle(), INFINITE) } != WAIT_OBJECT_0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the child handle is live and code is writable.
        if unsafe { GetExitCodeProcess(child.as_raw_handle(), &mut code) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(code.cast_signed())
    };
    match launch() {
        Ok(code) => NativeExit::check(code),
        Err(error) => {
            eprintln!(
                "Request administrator permission or wait for elevated setup failed: {error}"
            );
            NativeExit::check(1)
        }
    }
}
