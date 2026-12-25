//! Server startup policy, without depending on the Windows presentation host.

use weasel_ipc::{Command, RequestHeader};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Invocation {
    Run,
    Update,
    Quit,
    UserDirectory,
    InstallDirectory,
    Ascii(bool),
}

impl Invocation {
    fn parse(command_line: &[u16]) -> Self {
        // WinMain receives the entire raw command tail. Preserve the original
        // exact, case-sensitive comparisons instead of splitting or normalizing.
        let is = |option: &str| command_line.iter().copied().eq(option.encode_utf16());
        if is("/userdir") {
            Self::UserDirectory
        } else if is("/weaseldir") {
            Self::InstallDirectory
        } else if is("/ascii") {
            Self::Ascii(true)
        } else if is("/nascii") {
            Self::Ascii(false)
        } else if is("/q") || is("/quit") {
            Self::Quit
        } else if is("/update") {
            Self::Update
        } else {
            Self::Run
        }
    }
}

/// The remaining platform-specific effect, evaluated on the native UI thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Next {
    Exit,
    Run,
    RunWithUpdate,
    OpenUserDirectory,
    OpenInstallDirectory,
    Failed,
}

const RESTART_ATTEMPTS: usize = 10;
const RESTART_DELAY: std::time::Duration = std::time::Duration::from_millis(50);

/// Coordinate startup with the existing instance. The transport callback
/// returns whether a connection was established, not whether its reply
/// survived shutdown. A failure to read the reply does not undo the request.
pub fn coordinate(
    command_line: &[u16],
    ascii_enable: u32,
    ascii_disable: u32,
    mut send: impl FnMut(RequestHeader) -> bool,
    mut instance_present: impl FnMut() -> bool,
    mut wait: impl FnMut(std::time::Duration),
) -> Next {
    let invocation = Invocation::parse(command_line);
    match invocation {
        Invocation::UserDirectory => return Next::OpenUserDirectory,
        Invocation::InstallDirectory => return Next::OpenInstallDirectory,
        Invocation::Ascii(enable) => {
            let parameter = if enable { ascii_enable } else { ascii_disable };
            send(RequestHeader::new(Command::TrayCommand, parameter, 0));
            return Next::Exit;
        }
        Invocation::Quit => {
            send(RequestHeader::new(Command::ShutdownServer, 0, 0));
            return Next::Exit;
        }
        Invocation::Run | Invocation::Update => {}
    }

    let shutdown = RequestHeader::new(Command::ShutdownServer, 0, 0);
    if send(shutdown) {
        // Probe with a fresh connection every time: retaining the original
        // handle can report a false positive after the listener has exited.
        // The listener can exit before the old process finishes cleanup;
        // require the instance mutex to disappear too.
        let mut stopped = false;
        for _ in 0..RESTART_ATTEMPTS {
            wait(RESTART_DELAY);
            if !send(shutdown) && !instance_present() {
                stopped = true;
                break;
            }
        }
        if !stopped {
            return Next::Exit;
        }
    } else if instance_present() {
        // A failed connection is not proof that the existing process exited.
        return Next::Exit;
    }

    match invocation {
        Invocation::Update => Next::RunWithUpdate,
        _ => Next::Run,
    }
}

#[cfg(all(windows, feature = "native-host"))]
pub(crate) mod windows;

#[cfg(test)]
mod tests;
