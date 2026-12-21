use std::io;

use super::{ipc::MaintenanceClient, process::Exclusive};

// The two command IDs are pinned by the assertions against WeaselIPC.h.
const ENTER: u32 = 0x8009;
const LEAVE: u32 = 0x800a;
const LOCK: windows_sys::core::PCWSTR = windows_sys::w!("WeaselDeployerMutex");

// The C++ GUI and CLI share the legacy mutex so the existing server can
// detect active maintenance before opening the user's databases.
pub struct Maintenance {
    lock: Option<Exclusive>,
    name: Vec<u16>,
    client: Option<MaintenanceClient>,
    resume: bool,
}

impl Maintenance {
    pub fn acquire(name: Vec<u16>) -> io::Result<Option<Self>> {
        // SAFETY: LOCK is a static, NUL-terminated UTF-16 literal.
        unsafe { Self::acquire_with_mutex(name, LOCK) }
    }

    // The caller supplies a live, NUL-terminated mutex name.
    pub(crate) unsafe fn acquire_with_mutex(
        name: Vec<u16>,
        mutex: windows_sys::core::PCWSTR,
    ) -> io::Result<Option<Self>> {
        // SAFETY: the caller guarantees the Win32 name's lifetime and terminator.
        let lock = unsafe { Exclusive::acquire_raw(mutex) }?;
        Ok(lock.map(|lock| Self {
            lock: Some(lock),
            name,
            client: None,
            resume: false,
        }))
    }

    fn notify(&mut self, command: u32, required: bool) -> io::Result<()> {
        if self.client.is_none() {
            match MaintenanceClient::connect(&self.name) {
                Ok(client) => self.client = Some(client),
                Err(error) if !required && error.kind() == io::ErrorKind::NotFound => return Ok(()),
                Err(error) => return Err(error),
            }
        }
        self.client.as_mut().expect("connected above").send(command)
    }

    pub fn enter(&mut self, required: bool) -> io::Result<()> {
        // A lost reply doesn't tell us whether the server applied the
        // request. Arrange recovery even when reading the acknowledgement fails.
        self.resume = true;
        self.notify(ENTER, required)
    }

    pub fn finish(&mut self) -> io::Result<()> {
        // Close before the server restarts Rime. It checks this mutex when
        // choosing whether to leave maintenance.
        self.lock.take();
        if std::mem::take(&mut self.resume) {
            self.notify(LEAVE, false)?;
        }
        Ok(())
    }

    #[cfg(feature = "deploy-cli")]
    pub fn enter_manual(mut self) -> io::Result<()> {
        self.enter(true)?;
        // The operator explicitly asked to keep the service in maintenance.
        self.resume = false;
        Ok(())
    }

    #[cfg(feature = "deploy-cli")]
    pub fn leave_manual(mut self) -> io::Result<()> {
        self.lock.take();
        self.notify(LEAVE, true)
    }
}

impl Drop for Maintenance {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}
