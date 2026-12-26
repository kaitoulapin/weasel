//! Session-scoped pipe identity, shared by producer and authenticated client.
use std::{
    ffi::c_void,
    io,
    mem::size_of,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::{ERROR_ACCESS_DENIED, HANDLE, LocalFree},
    Security::{
        Authorization::ConvertSidToStringSidW, GetTokenInformation, TOKEN_QUERY, TOKEN_USER,
        TokenUser,
    },
    System::Threading::{
        GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_DUP_HANDLE,
        PROCESS_QUERY_LIMITED_INFORMATION,
    },
};
pub(in crate::graphics) struct LocalAlloc(pub(in crate::graphics) *mut c_void);
impl Drop for LocalAlloc {
    fn drop(&mut self) {
        // SAFETY: ownership was transferred by a successful LocalAlloc-backed API.
        unsafe { LocalFree(self.0) };
    }
}
pub(in crate::graphics) fn user_sid(process: HANDLE) -> io::Result<String> {
    let mut token = null_mut();
    // SAFETY: the process handle is live and the token output is writable.
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: successful OpenProcessToken transfers one owned handle.
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    let mut bytes = 0u32;
    // SAFETY: null buffer and zero length query the required storage size.
    unsafe { GetTokenInformation(token.as_raw_handle(), TokenUser, null_mut(), 0, &mut bytes) };
    if bytes < size_of::<TOKEN_USER>() as u32 || bytes > 64 * 1024 {
        return Err(io::Error::last_os_error());
    }
    let mut buffer = vec![0usize; (bytes as usize).div_ceil(size_of::<usize>())];
    // SAFETY: aligned buffer has at least the required length and remains alive.
    if unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            buffer.as_mut_ptr().cast(),
            bytes,
            &mut bytes,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let mut raw = null_mut();
    // SAFETY: successful token query populated the SID within the live buffer.
    let sid = unsafe { &*buffer.as_ptr().cast::<TOKEN_USER>() }.User.Sid;
    // SAFETY: SID is owned by the token information buffer; output is writable.
    if unsafe { ConvertSidToStringSidW(sid, &mut raw) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let _guard = LocalAlloc(raw.cast());
    // SAFETY: the API returns a null-terminated UTF-16 SID for the live allocation.
    unsafe { windows::core::PWSTR(raw).to_string() }.map_err(|_| io::ErrorKind::InvalidData.into())
}
pub(in crate::graphics) fn current_sid() -> io::Result<String> {
    // SAFETY: GetCurrentProcess returns the live current-process pseudo-handle.
    user_sid(unsafe { GetCurrentProcess() })
}
pub fn endpoint_name() -> io::Result<String> {
    Ok(format!(
        r"\\.\pipe\rabbit-render-v1-{}-{}",
        current_sid()?,
        crate::process::session_id()?
    ))
}

/// Keep the kernel process identity alive through authentication and transfer.
/// A medium renderer cannot open a high-integrity host for duplication, but
/// may still open it for the original SID and session checks. Never broaden ACLs.
pub(in crate::graphics) fn open_peer_process(pid: u32) -> io::Result<(OwnedHandle, bool)> {
    // SAFETY: non-inheritable handle to the process identified by the kernel.
    let mut raw = unsafe {
        OpenProcess(
            PROCESS_DUP_HANDLE | PROCESS_QUERY_LIMITED_INFORMATION,
            0,
            pid,
        )
    };
    let mut can_duplicate = true;
    if raw.is_null() {
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(ERROR_ACCESS_DENIED as i32) {
            return Err(error);
        }
        // SAFETY: query-only access permits authentication without weakening security.
        raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        can_duplicate = false;
    }
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: successful OpenProcess transfers one owned handle.
    Ok((unsafe { OwnedHandle::from_raw_handle(raw) }, can_duplicate))
}
