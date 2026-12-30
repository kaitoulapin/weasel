//! Scheduling priority and thread-bound temporary boosts.
use std::{
    io,
    marker::PhantomData,
    os::windows::io::{FromRawHandle, OwnedHandle},
    rc::Rc,
};

/// Lower only the owned log writer. It must not contend with cold IPC
/// workers at the same base priority; the input process keeps its priority.
#[cfg(feature = "logging")]
pub(crate) fn lower_current_log_writer() -> io::Result<()> {
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
    };
    // SAFETY: the pseudo-handle refers only to the calling thread.
    if unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) } == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// Raise only the engine's dedicated input worker above ordinary background
/// CPU work. The process stays in its existing priority class.
pub fn prioritize_current_input_thread() -> io::Result<()> {
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL,
    };
    // SAFETY: the current-thread pseudo-handle is valid and is not owned.
    if unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL) } == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// Temporarily boost a service-side IPC worker while it handles an input
/// request. Not Send: the previous priority must be restored on this thread.
pub struct InputPriorityGuard {
    previous: Option<i32>,
    _thread: PhantomData<Rc<()>>,
}
impl InputPriorityGuard {
    pub fn acquire() -> io::Result<Self> {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, GetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL,
        };
        // SAFETY: the current-thread pseudo-handle is valid.
        let previous = unsafe { GetThreadPriority(GetCurrentThread()) };
        // WinBase.h defines THREAD_PRIORITY_ERROR_RETURN as MAXLONG.
        if previous == i32::MAX {
            return Err(io::Error::last_os_error());
        }
        let previous = if previous < THREAD_PRIORITY_ABOVE_NORMAL {
            prioritize_current_input_thread()?;
            Some(previous)
        } else {
            None
        };
        Ok(Self {
            previous,
            _thread: PhantomData,
        })
    }
}
impl Drop for InputPriorityGuard {
    fn drop(&mut self) {
        if let Some(previous) = self.previous {
            use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority};
            // SAFETY: the guard cannot move threads and restores a valid priority.
            unsafe { SetThreadPriority(GetCurrentThread(), previous) };
        }
    }
}
/// Read the actual Windows scheduling class of an identified live process.
pub(crate) fn priority_class_name(pid: u32) -> Option<&'static str> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::Threading::{
        ABOVE_NORMAL_PRIORITY_CLASS, BELOW_NORMAL_PRIORITY_CLASS, GetPriorityClass,
        HIGH_PRIORITY_CLASS, IDLE_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS, OpenProcess,
        PROCESS_QUERY_LIMITED_INFORMATION, REALTIME_PRIORITY_CLASS,
    };
    // SAFETY: query-only process access; a successful handle is owned.
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if raw.is_null() {
        return None;
    }
    // SAFETY: successful OpenProcess transfers ownership.
    let process = unsafe { OwnedHandle::from_raw_handle(raw) };
    // SAFETY: the owned process handle is live.
    match unsafe { GetPriorityClass(process.as_raw_handle()) } {
        IDLE_PRIORITY_CLASS => Some("idle"),
        BELOW_NORMAL_PRIORITY_CLASS => Some("below_normal"),
        NORMAL_PRIORITY_CLASS => Some("normal"),
        ABOVE_NORMAL_PRIORITY_CLASS => Some("above_normal"),
        HIGH_PRIORITY_CLASS => Some("high"),
        REALTIME_PRIORITY_CLASS => Some("realtime"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "logging")]
    #[test]
    fn log_writer_priority_is_local_to_its_thread() {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, GetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
        };
        // SAFETY: query only the pseudo-handle of this test thread.
        let original = unsafe { GetThreadPriority(GetCurrentThread()) };
        std::thread::spawn(|| {
            lower_current_log_writer().unwrap();
            // SAFETY: query only the isolated writer thread.
            let actual = unsafe { GetThreadPriority(GetCurrentThread()) };
            assert_eq!(actual, THREAD_PRIORITY_BELOW_NORMAL);
        })
        .join()
        .unwrap();
        // SAFETY: the parent thread is still running and unchanged.
        assert_eq!(unsafe { GetThreadPriority(GetCurrentThread()) }, original);
    }
    #[test]
    fn input_priority_guard_restores_original_thread_priority() {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, GetThreadPriority, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL,
            THREAD_PRIORITY_NORMAL,
        };
        std::thread::spawn(|| {
            // SAFETY: this test owns the current thread.
            assert_ne!(
                // SAFETY: this test owns the current thread.
                unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_NORMAL) },
                0
            );
            let priority = || {
                // SAFETY: GetCurrentThread returns a valid pseudo-handle for the calling thread.
                unsafe { GetThreadPriority(GetCurrentThread()) }
            };
            let outer = InputPriorityGuard::acquire().unwrap();
            assert_eq!(priority(), THREAD_PRIORITY_ABOVE_NORMAL);
            let nested = InputPriorityGuard::acquire().unwrap();
            drop(nested);
            assert_eq!(priority(), THREAD_PRIORITY_ABOVE_NORMAL);
            drop(outer);
            assert_eq!(priority(), THREAD_PRIORITY_NORMAL);
        })
        .join()
        .unwrap();
    }
}
