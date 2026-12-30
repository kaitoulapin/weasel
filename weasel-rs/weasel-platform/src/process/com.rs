//! Balanced COM apartment initialization on the creating thread.
use std::{marker::PhantomData, ptr::null, rc::Rc};
use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};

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
}
