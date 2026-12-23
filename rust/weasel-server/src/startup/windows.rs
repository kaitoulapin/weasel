//! The Windows startup transport and named single-instance guard.

use std::io;
use weasel_ipc::{
    RequestHeader,
    client::{HeaderClient, current_user_pipe_name, current_username},
};
use weasel_platform::process::NamedMutex;
use windows_sys::Win32::Foundation::ERROR_ALREADY_EXISTS;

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
    _guard: NamedMutex,
}

impl InstanceGuard {
    pub(crate) fn current_user() -> io::Result<Self> {
        Self::acquire(&instance_name_for_current_user()?)
    }

    fn present(name: &[u16]) -> bool {
        NamedMutex::present(name)
    }

    fn acquire(name: &[u16]) -> io::Result<Self> {
        let terminated = name.iter().copied().chain([0]).collect::<Vec<_>>();
        NamedMutex::acquire_terminated(&terminated, false)?
            .map(|guard| Self { _guard: guard })
            .ok_or_else(|| io::Error::from_raw_os_error(ERROR_ALREADY_EXISTS as i32))
    }
}

#[cfg(test)]
mod tests;
