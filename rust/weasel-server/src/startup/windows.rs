//! The Windows startup transport and named single-instance guard.

use std::io;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::ptr::null;

use weasel_ipc::{
    RequestHeader,
    client::{HeaderClient, current_user_pipe_name, current_username},
};
use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND, GetLastError};
use windows_sys::Win32::System::Threading::{
    CreateMutexW, OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE,
};

use super::{Next, coordinate};

pub(crate) fn run(command_line: &[u16], ascii_enable: u32, ascii_disable: u32) -> Next {
    // Delay username lookup until a command actually needs IPC.
    let mut pipe_name = None;
    let mut instance_name = None;
    coordinate(
        command_line,
        ascii_enable,
        ascii_disable,
        |request| {
            let name = pipe_name.get_or_insert_with(current_user_pipe_name);
            name.as_ref().is_ok_and(|name| send_control(name, request))
        },
        || {
            let name = instance_name.get_or_insert_with(instance_name_for_current_user);
            name.as_ref()
                .map_or(true, |name| InstanceGuard::present(name))
        },
        std::thread::sleep,
    )
}

fn send_control(name: &[u16], request: RequestHeader) -> bool {
    let Ok(mut client) = HeaderClient::connect(name) else {
        return false;
    };
    // An existing server may close immediately after processing shutdown.
    // Connection success is the legacy startup policy's observation.
    let _ = client.send(request);
    true
}

fn instance_name_for_current_user() -> io::Result<Vec<u16>> {
    let mut name = "(WEASEL)Furandōru-Sukāretto-"
        .encode_utf16()
        .collect::<Vec<_>>();
    name.extend(current_username()?);
    Ok(name)
}

/// Presence of the named object, not mutex ownership, is the singleton
/// invariant. Dropping the last handle removes the object.
pub(crate) struct InstanceGuard {
    _handle: OwnedHandle,
}

impl InstanceGuard {
    pub(crate) fn current_user() -> io::Result<Self> {
        Self::acquire(&instance_name_for_current_user()?)
    }

    fn present(name: &[u16]) -> bool {
        let terminated = name.iter().copied().chain([0]).collect::<Vec<_>>();
        // SAFETY: the name is terminated and only presence is queried.
        let raw = unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, 0, terminated.as_ptr()) };
        if raw.is_null() {
            // An access error cannot establish that the previous instance has exited.
            return unsafe { GetLastError() } != ERROR_FILE_NOT_FOUND;
        }
        // SAFETY: this newly opened handle must be closed immediately or
        // the observer itself would keep the named object alive.
        drop(unsafe { OwnedHandle::from_raw_handle(raw) });
        true
    }

    fn acquire(name: &[u16]) -> io::Result<Self> {
        if name.is_empty() || name.contains(&0) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let terminated = name.iter().copied().chain([0]).collect::<Vec<_>>();
        // SAFETY: the name is NUL-terminated and CreateMutexW receives
        // default security and does not acquire ownership.
        let raw = unsafe { CreateMutexW(null(), 0, terminated.as_ptr()) };
        // SAFETY: read the status before any other Windows call.
        let status = unsafe { GetLastError() };
        if raw.is_null() {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        // SAFETY: the non-null return is a new owned handle, even if the
        // object existed. Dropping it on rejection is required.
        let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
        if status == ERROR_ALREADY_EXISTS {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        Ok(Self { _handle: handle })
    }
}

#[cfg(test)]
mod tests;
