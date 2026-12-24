use std::io;

use super::process::Exclusive;

use weasel_ipc::{Command, RequestHeader, client::HeaderClient};

const LOCK: &str = "WeaselDeployerMutex";

// Keep the server's maintenance mutex name: the server checks it before
// opening the user's databases.
pub struct Maintenance {
    state: State,
    name: Vec<u16>,
    client: Option<HeaderClient>,
}

enum State {
    Acquired(Exclusive),
    Entered(Exclusive),
    Finished,
}

impl Maintenance {
    pub fn acquire(name: Vec<u16>) -> io::Result<Option<Self>> {
        let mutex: Vec<u16> = LOCK.encode_utf16().collect();
        Self::acquire_with_mutex(name, &mutex)
    }

    pub(crate) fn acquire_with_mutex(name: Vec<u16>, mutex: &[u16]) -> io::Result<Option<Self>> {
        let lock = Exclusive::acquire_named(mutex)?;
        Ok(lock.map(|lock| Self {
            state: State::Acquired(lock),
            name,
            client: None,
        }))
    }

    fn notify(&mut self, command: Command, required: bool) -> io::Result<()> {
        let client = match &mut self.client {
            Some(client) => client,
            None => match HeaderClient::connect(&self.name) {
                Ok(client) => self.client.insert(client),
                Err(error) if !required && error.kind() == io::ErrorKind::NotFound => return Ok(()),
                Err(error) => return Err(error),
            },
        };
        client.send(RequestHeader::new(command, 0, 0)).map(|_| ())
    }

    pub fn enter(&mut self, required: bool) -> io::Result<()> {
        // A lost reply doesn't tell us whether the server applied the
        // request. Arrange recovery even when reading the acknowledgement fails.
        match std::mem::replace(&mut self.state, State::Finished) {
            State::Acquired(lock) => self.state = State::Entered(lock),
            state => {
                self.state = state;
                return Err(io::Error::other("maintenance has already been entered"));
            }
        }
        self.notify(Command::StartMaintenance, required)
    }

    pub fn finish(mut self) -> io::Result<()> {
        self.release()
    }

    fn release(&mut self) -> io::Result<()> {
        // Release the named object before the server restarts Rime. Taking
        // the state also makes Drop idempotent, even if the resume fails.
        match std::mem::replace(&mut self.state, State::Finished) {
            State::Acquired(lock) => drop(lock),
            State::Entered(lock) => {
                drop(lock);
                self.notify(Command::EndMaintenance, false)?;
            }
            State::Finished => {}
        }
        Ok(())
    }

    #[cfg(feature = "deploy-cli")]
    pub fn leave_manual(mut self) -> io::Result<()> {
        match std::mem::replace(&mut self.state, State::Finished) {
            State::Acquired(lock) | State::Entered(lock) => drop(lock),
            State::Finished => return Ok(()),
        }
        self.notify(Command::EndMaintenance, true)
    }
}

impl Drop for Maintenance {
    fn drop(&mut self) {
        let _ = self.release();
    }
}

#[cfg(test)]
#[allow(unsafe_code, reason = "isolated Win32 named-pipe fixture")]
mod tests;
