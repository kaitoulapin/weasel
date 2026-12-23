use std::io;

use super::process::Exclusive;

use weasel_ipc::{Command, RequestHeader, client::HeaderClient};

const LOCK: &str = "WeaselDeployerMutex";

// Keep the server's maintenance mutex name: the server checks it before
// opening the user's databases.
pub struct Maintenance {
    lock: Option<Exclusive>,
    name: Vec<u16>,
    client: Option<HeaderClient>,
    resume: bool,
}

impl Maintenance {
    pub fn acquire(name: Vec<u16>) -> io::Result<Option<Self>> {
        let mutex: Vec<u16> = LOCK.encode_utf16().chain([0]).collect();
        Self::acquire_with_mutex(name, &mutex)
    }

    pub(crate) fn acquire_with_mutex(name: Vec<u16>, mutex: &[u16]) -> io::Result<Option<Self>> {
        let lock = Exclusive::acquire_named(mutex)?;
        Ok(lock.map(|lock| Self {
            lock: Some(lock),
            name,
            client: None,
            resume: false,
        }))
    }

    fn notify(&mut self, command: Command, required: bool) -> io::Result<()> {
        if self.client.is_none() {
            match HeaderClient::connect(&self.name) {
                Ok(client) => self.client = Some(client),
                Err(error) if !required && error.kind() == io::ErrorKind::NotFound => return Ok(()),
                Err(error) => return Err(error),
            }
        }
        self.client
            .as_mut()
            .expect("connected above")
            .send(RequestHeader::new(command, 0, 0))
            .map(|_| ())
    }

    pub fn enter(&mut self, required: bool) -> io::Result<()> {
        // A lost reply doesn't tell us whether the server applied the
        // request. Arrange recovery even when reading the acknowledgement fails.
        self.resume = true;
        self.notify(Command::StartMaintenance, required)
    }

    pub fn finish(&mut self) -> io::Result<()> {
        // Close before the server restarts Rime. It checks this mutex when
        // choosing whether to leave maintenance.
        self.lock.take();
        if std::mem::take(&mut self.resume) {
            self.notify(Command::EndMaintenance, false)?;
        }
        Ok(())
    }

    #[cfg(feature = "deploy-cli")]
    pub fn leave_manual(mut self) -> io::Result<()> {
        self.lock.take();
        self.notify(Command::EndMaintenance, true)
    }
}

impl Drop for Maintenance {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

#[cfg(test)]
#[allow(unsafe_code, reason = "isolated Win32 named-pipe fixture")]
mod tests;
