use std::io;
#[cfg(any(feature = "deployer-exe", feature = "config-api"))]
use std::marker::PhantomData;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::ptr::null;
#[cfg(any(feature = "deployer-exe", feature = "config-api"))]
use std::rc::Rc;

use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
#[cfg(any(feature = "deployer-exe", feature = "config-api"))]
use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::core::PCWSTR;

const INSTANCE_NAME: PCWSTR = windows_sys::w!("WeaselDeployerExclusiveMutex");

/// One successful COM initialization on this thread, including S_FALSE.
#[cfg(any(feature = "deployer-exe", feature = "config-api"))]
pub struct Sta(PhantomData<Rc<()>>);

#[cfg(any(feature = "deployer-exe", feature = "config-api"))]
impl Sta {
    pub fn new() -> Result<Self, i32> {
        // SAFETY: the first argument is reserved and must be null.
        let status = unsafe { CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) };
        if status < 0 {
            return Err(status);
        }
        Ok(Self(PhantomData))
    }
}

#[cfg(any(feature = "deployer-exe", feature = "config-api"))]
impl Drop for Sta {
    fn drop(&mut self) {
        // SAFETY: construction succeeded, and the guard cannot move threads.
        unsafe { CoUninitialize() };
    }
}

/// Presence of the legacy single-instance object for this process.
pub struct Exclusive {
    _handle: OwnedHandle,
}

impl Exclusive {
    pub fn acquire() -> io::Result<Option<Self>> {
        // SAFETY: the Win32 name is a static NUL-terminated literal.
        unsafe { Self::acquire_raw(INSTANCE_NAME) }
    }

    pub(crate) unsafe fn acquire_raw(name: PCWSTR) -> io::Result<Option<Self>> {
        // SAFETY: the caller supplies a live, NUL-terminated UTF-16 name.
        // Null security attributes preserve the native caller's defaults.
        let handle = unsafe { CreateMutexW(null(), 1, name) };
        // SAFETY: GetLastError immediately follows CreateMutexW; any later
        // OS call (including cleanup) might otherwise change its result.
        let status = unsafe { GetLastError() };
        if handle.is_null() {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        // SAFETY: CreateMutexW returned a new handle owned by this process.
        let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
        if status == ERROR_ALREADY_EXISTS {
            // Close our duplicate handle without acquiring the mutex.
            return Ok(None);
        }
        Ok(Some(Self { _handle: handle }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(any(feature = "deployer-exe", feature = "config-api"))]
    use windows_sys::Win32::System::Com::COINIT_MULTITHREADED;

    #[test]
    #[cfg(any(feature = "deployer-exe", feature = "config-api"))]
    fn successful_sta_calls_balance_including_s_false() {
        std::thread::spawn(|| {
            let first = Sta::new().expect("initialize STA");
            let second = Sta::new().expect("nested STA also succeeds");
            drop(second);
            drop(first);
            // A new apartment model can initialize on this thread only if
            // both successful STA calls have been balanced.
            // SAFETY: the first argument is reserved and must be null.
            let status = unsafe { CoInitializeEx(null(), COINIT_MULTITHREADED as u32) };
            assert_eq!(status, 0);
            assert!(Sta::new().is_err(), "cannot switch an existing MTA to STA");
            // SAFETY: the preceding MTA initialization returned S_OK.
            unsafe { CoUninitialize() };
        })
        .join()
        .unwrap();
    }

    #[test]
    fn duplicate_instance_is_rejected_and_the_handle_is_closed() {
        let name: Vec<u16> = format!(
            "WeaselDeployerTest-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        )
        .encode_utf16()
        .chain([0])
        .collect();
        // SAFETY: the terminated name stays live during all three calls.
        let acquire = || unsafe { Exclusive::acquire_raw(name.as_ptr()).unwrap() };
        let first = acquire().unwrap();
        assert!(acquire().is_none());
        drop(first);
        assert!(acquire().is_some());
    }
}
