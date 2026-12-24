use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::null,
    sync::atomic::{AtomicBool, Ordering},
};
use windows_sys::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, GetLastError, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::System::Console::{CTRL_BREAK_EVENT, CTRL_C_EVENT, SetConsoleCtrlHandler};
use windows_sys::Win32::System::Threading::{
    CreateEventW, EVENT_MODIFY_STATE, OpenEventW, SetEvent, WaitForSingleObject,
};

static REGISTERED: AtomicBool = AtomicBool::new(false);

static INTERRUPTED: AtomicBool = AtomicBool::new(false);

pub struct NamedEvent(OwnedHandle);

impl NamedEvent {
    pub fn create(name: &str) -> io::Result<Self> {
        if name.is_empty() || name.contains('\0') {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
        // SAFETY: the name is NUL-terminated. Use default security and a
        // non-inheritable handle so the stop event stays local to the owner.
        let raw = unsafe { CreateEventW(null(), 1, 0, name.as_ptr()) };
        // SAFETY: inspect the status before any call can overwrite it.
        let error = unsafe { GetLastError() };
        if raw.is_null() {
            return Err(io::Error::from_raw_os_error(error as i32));
        }
        // SAFETY: CreateEventW returned an owned handle.
        let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
        if error == ERROR_ALREADY_EXISTS {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "a foreground maintenance session is already registered",
            ));
        }
        Ok(Self(handle))
    }

    pub fn signal(name: &str) -> io::Result<bool> {
        if name.is_empty() || name.contains('\0') {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
        // SAFETY: the name is NUL-terminated for the duration of OpenEventW.
        let raw = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr()) };
        if raw.is_null() {
            let error = io::Error::last_os_error();
            return if error.kind() == io::ErrorKind::NotFound {
                Ok(false)
            } else {
                Err(error)
            };
        }
        // SAFETY: OpenEventW returned an owned handle with permission to signal.
        let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
        // SAFETY: the owned event stays live through SetEvent.
        if unsafe { SetEvent(handle.as_raw_handle()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(true)
    }

    pub fn wait(&self, interrupted: impl Fn() -> bool) -> io::Result<()> {
        while !interrupted() {
            // SAFETY: self owns the live event. The short wait lets the main
            // thread notice Ctrl+C without sharing handles with the callback.
            match unsafe { WaitForSingleObject(self.0.as_raw_handle(), 100) } {
                WAIT_OBJECT_0 => break,
                WAIT_TIMEOUT => continue,
                _ => return Err(io::Error::last_os_error()),
            }
        }
        Ok(())
    }
}

// Let a child still receive Ctrl+C / Ctrl+Break. The parent stays alive
// until it can release the mutex and ask Weasel to resume.
unsafe extern "system" fn defer_console_interrupt(event: u32) -> i32 {
    if matches!(event, CTRL_C_EVENT | CTRL_BREAK_EVENT) {
        INTERRUPTED.store(true, Ordering::Relaxed);
        1
    } else {
        0
    }
}

pub struct ConsoleInterruptGuard(());

impl ConsoleInterruptGuard {
    pub fn register() -> io::Result<Self> {
        if REGISTERED.swap(true, Ordering::AcqRel) {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        INTERRUPTED.store(false, Ordering::Relaxed);
        // SAFETY: the static callback only updates an atomic flag.
        if unsafe { SetConsoleCtrlHandler(Some(defer_console_interrupt), 1) } == 0 {
            let error = io::Error::last_os_error();
            REGISTERED.store(false, Ordering::Release);
            return Err(error);
        }
        Ok(Self(()))
    }

    pub fn interrupted(&self) -> bool {
        INTERRUPTED.load(Ordering::Relaxed)
    }
}

impl Drop for ConsoleInterruptGuard {
    fn drop(&mut self) {
        // SAFETY: remove the same static callback registered by this guard.
        unsafe { SetConsoleCtrlHandler(Some(defer_console_interrupt), 0) };
        REGISTERED.store(false, Ordering::Release);
    }
}
