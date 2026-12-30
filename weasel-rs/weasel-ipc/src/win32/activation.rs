//! Windows activation endpoint ownership, session identity and foreground permission.
pub(crate) use super::pipe::open_overlapped;
use std::{
    io,
    os::windows::io::{AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle},
    ptr::null,
};
use windows_sys::Win32::{
    Foundation::INVALID_HANDLE_VALUE,
    Storage::FileSystem::{
        FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX,
    },
    System::{
        Pipes::{
            CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeClientSessionId,
            GetNamedPipeServerProcessId, PIPE_READMODE_MESSAGE, PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_TYPE_MESSAGE, PIPE_WAIT,
        },
        RemoteDesktop::ProcessIdToSessionId,
        Threading::GetCurrentProcessId,
    },
    UI::WindowsAndMessaging::AllowSetForegroundWindow,
};

pub fn session_id() -> io::Result<u32> {
    let mut id = 0;
    // SAFETY: Provide valid writable storage and the current process ID.
    if unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut id) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(id)
}

pub(crate) fn create_activation_pipe(name: &[u16]) -> io::Result<OwnedHandle> {
    if name.last() != Some(&0) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    // SAFETY: name is NUL-terminated. Default security, remote clients
    // rejected, and first-instance flag supply atomic election.
    let pipe = unsafe {
        CreateNamedPipeW(
            name.as_ptr(),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED,
            PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            16,
            16,
            0,
            null(),
        )
    };
    if pipe == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: this is the newly created unique handle.
    Ok(unsafe { OwnedHandle::from_raw_handle(pipe) })
}

pub(crate) fn allow_server_foreground(client: BorrowedHandle<'_>) {
    let mut pid = 0;
    // SAFETY: client is a live pipe; pid points to writable storage.
    if unsafe { GetNamedPipeServerProcessId(client.as_raw_handle(), &mut pid) } != 0 {
        // SAFETY: Windows enforces foreground rules. Failure does not prevent navigation.
        unsafe { AllowSetForegroundWindow(pid) };
    }
}

pub(crate) fn client_in_session(pipe: BorrowedHandle<'_>, session: u32) -> bool {
    let mut client_session = 0;
    // SAFETY: the handle is live and output storage writable.
    (unsafe { GetNamedPipeClientSessionId(pipe.as_raw_handle(), &mut client_session) } != 0)
        && client_session == session
}

pub(crate) fn disconnect(pipe: BorrowedHandle<'_>) {
    // SAFETY: the handle remains live. The caller drains pending operations;
    // DisconnectNamedPipe does not access client buffers.
    unsafe { DisconnectNamedPipe(pipe.as_raw_handle()) };
}
