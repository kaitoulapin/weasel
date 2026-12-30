//! Synchronous pipe fixtures (test-only).
use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{ERROR_PIPE_CONNECTED, INVALID_HANDLE_VALUE},
    Storage::FileSystem::{FlushFileBuffers, PIPE_ACCESS_DUPLEX, ReadFile, WriteFile},
    System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_MESSAGE, PIPE_TYPE_MESSAGE},
};

pub(crate) fn server(name: &[u16]) -> OwnedHandle {
    let name = name.iter().copied().chain([0]).collect::<Vec<_>>();
    // SAFETY: the name is NUL-terminated, and the fixture uses synchronous
    // message mode and default security in a uniquely named local pipe.
    let raw = unsafe {
        CreateNamedPipeW(
            name.as_ptr(),
            PIPE_ACCESS_DUPLEX,
            PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE,
            1,
            4096,
            4096,
            0,
            null(),
        )
    };
    assert_ne!(raw, INVALID_HANDLE_VALUE, "{}", io::Error::last_os_error());
    // SAFETY: CreateNamedPipeW succeeded and transfers ownership to the fixture.
    unsafe { OwnedHandle::from_raw_handle(raw) }
}

pub(crate) fn accept(pipe: &OwnedHandle) {
    // SAFETY: the handle is live and synchronous; no OVERLAPPED is needed.
    let ok = unsafe { ConnectNamedPipe(pipe.as_raw_handle(), null_mut()) };
    if ok == 0 {
        assert_eq!(
            io::Error::last_os_error().raw_os_error(),
            Some(ERROR_PIPE_CONNECTED as i32)
        );
    }
}

pub(crate) fn flush(pipe: &OwnedHandle) {
    // SAFETY: the fixture owns the live pipe. Flush waits for the client to
    // read the last reply before the fixture closes its end of the connection.
    assert_ne!(unsafe { FlushFileBuffers(pipe.as_raw_handle()) }, 0);
}

// Synchronous fixtures only; production uses the shared cancellation-safe adapter.
pub(crate) fn write<const N: usize>(pipe: &OwnedHandle, buffer: &[u8; N]) -> io::Result<()> {
    let mut written = 0;
    let size = u32::try_from(buffer.len()).map_err(|_| io::ErrorKind::InvalidInput)?;
    // SAFETY: the synchronous handle and initialized buffer are live through
    // the call; the byte count is writable and no OVERLAPPED is used.
    if unsafe {
        WriteFile(
            pipe.as_raw_handle(),
            buffer.as_ptr(),
            size,
            &mut written,
            null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    if written != size {
        return Err(io::ErrorKind::WriteZero.into());
    }
    Ok(())
}

pub(crate) fn read<const N: usize>(pipe: &OwnedHandle, buffer: &mut [u8; N]) -> io::Result<()> {
    let mut received = 0;
    let size = u32::try_from(buffer.len()).map_err(|_| io::ErrorKind::InvalidInput)?;
    // SAFETY: the synchronous handle, output buffer and count are live through
    // the call. No overlapped work can outlive the borrowed buffer.
    if unsafe {
        ReadFile(
            pipe.as_raw_handle(),
            buffer.as_mut_ptr(),
            size,
            &mut received,
            null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    if received != size {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(())
}
