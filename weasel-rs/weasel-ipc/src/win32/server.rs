//! Native message-mode server pipe creation and non-consuming liveness probe.
use super::security::PipeSecurity;
use crate::MAX_FRAME_BYTES;
use std::{
    io,
    os::windows::io::{AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle},
};
use windows_sys::Win32::{
    Foundation::INVALID_HANDLE_VALUE,
    Storage::FileSystem::{FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX},
    System::Pipes::{
        CreateNamedPipeW, PIPE_READMODE_MESSAGE, PIPE_TYPE_MESSAGE, PIPE_UNLIMITED_INSTANCES,
        PIPE_WAIT, PeekNamedPipe,
    },
};

pub(crate) fn create_pipe(name: &[u16], security: &PipeSecurity) -> io::Result<OwnedHandle> {
    if name.last() != Some(&0) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    // SAFETY: listen owns the terminated name and the security descriptor
    // through CreateNamedPipeW. The new endpoint is overlapped, message mode.
    let raw = unsafe {
        CreateNamedPipeW(
            name.as_ptr(),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED,
            PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT,
            PIPE_UNLIMITED_INSTANCES,
            MAX_FRAME_BYTES as u32,
            MAX_FRAME_BYTES as u32,
            0,
            security.as_ptr(),
        )
    };
    if raw == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: successful CreateNamedPipeW returns exclusive ownership.
    Ok(unsafe { OwnedHandle::from_raw_handle(raw) })
}

pub(crate) fn peer_connected(pipe: BorrowedHandle<'_>) -> bool {
    // SAFETY: the live handle is borrowed through the call. The probe consumes
    // no bytes; all optional output pointers are null.
    unsafe {
        PeekNamedPipe(
            pipe.as_raw_handle(),
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        ) != 0
    }
}
