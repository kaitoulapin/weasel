use std::io;
use std::marker::PhantomData;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::ptr::null;
use std::rc::Rc;

use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows_sys::Win32::System::Threading::CreateMutexW;

const INSTANCE_NAME: &str = "WeaselDeployerExclusiveMutex";

/// One successful COM initialization on this thread, including S_FALSE.
pub struct Sta(PhantomData<Rc<()>>);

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

impl Drop for Sta {
    fn drop(&mut self) {
        // SAFETY: construction succeeded, and the guard cannot move threads.
        unsafe { CoUninitialize() };
    }
}

/// Exclusive configuration operation lock shared by the CLI and UI.
pub struct Exclusive {
    _handle: OwnedHandle,
}

impl Exclusive {
    pub fn acquire() -> io::Result<Option<Self>> {
        let name: Vec<u16> = INSTANCE_NAME.encode_utf16().chain([0]).collect();
        Self::acquire_named(&name)
    }

    pub(crate) fn acquire_named(name: &[u16]) -> io::Result<Option<Self>> {
        // A slice owns its validity for this call. Require exactly one final
        // terminator so no caller is responsible for raw pointer provenance.
        let Some((0, prefix)) = name.split_last().map(|(last, prefix)| (*last, prefix)) else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "mutex name must be NUL-terminated",
            ));
        };
        if prefix.is_empty() || prefix.contains(&0) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "mutex name must be nonempty and contain no interior NUL",
            ));
        }
        // SAFETY: name is verified terminated; the live slice covers the
        // entire name. Null security attributes preserve native defaults.
        let handle = unsafe { CreateMutexW(null(), 1, name.as_ptr()) };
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
    use windows_sys::Win32::System::Com::COINIT_MULTITHREADED;

    #[test]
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
    fn invalid_mutex_names_are_rejected_before_entering_win32() {
        for name in [&[][..], &[0], &[1], &[1, 0, 2, 0]] {
            assert_eq!(
                Exclusive::acquire_named(name).err().unwrap().kind(),
                io::ErrorKind::InvalidInput
            );
        }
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
        let acquire = || Exclusive::acquire_named(&name).unwrap();
        let first = acquire().unwrap();
        assert!(acquire().is_none());
        drop(first);
        assert!(acquire().is_some());
    }
}
