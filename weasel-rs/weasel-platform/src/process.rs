use std::io;
use std::marker::PhantomData;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::ptr::null;
use std::rc::Rc;

use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND, GetLastError};
use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows_sys::Win32::System::Threading::{
    CreateMutexW, OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE,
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

/// A named-object presence guard, not a thread-owned mutex lock.
/// Configuration and server startup use object existence as their protocol;
/// never acquire thread ownership, so there is no unbalanced ReleaseMutex.
pub struct NamedMutex {
    _handle: OwnedHandle,
}

fn terminated_name(name: &[u16]) -> io::Result<Vec<u16>> {
    if name.is_empty() || name.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "mutex name must be nonempty and contain no NUL",
        ));
    }
    Ok(name.iter().copied().chain([0]).collect())
}

impl NamedMutex {
    /// Observe presence without prolonging the lifetime of the named object.
    pub fn exists(name: &[u16]) -> io::Result<bool> {
        let terminated = terminated_name(name)?;
        // SAFETY: the name is terminated and only presence is queried.
        let raw = unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, 0, terminated.as_ptr()) };
        if raw.is_null() {
            // An access error is not proof that an instance has exited.
            let error = io::Error::last_os_error();
            return if error.raw_os_error() == Some(ERROR_FILE_NOT_FOUND as i32) {
                Ok(false)
            } else {
                Err(error)
            };
        }
        // SAFETY: this new handle is returned owned and must be closed immediately.
        drop(unsafe { OwnedHandle::from_raw_handle(raw) });
        Ok(true)
    }

    /// Atomically create a named object or report an existing owner.
    /// The input is un-terminated UTF-16, as with the pipe APIs.
    pub fn try_create(name: &[u16]) -> io::Result<Option<Self>> {
        let terminated = terminated_name(name)?;
        // SAFETY: name is terminated; default security with no thread ownership.
        let handle = unsafe { CreateMutexW(null(), 0, terminated.as_ptr()) };
        // SAFETY: inspect status immediately, before any other native call.
        let status = unsafe { GetLastError() };
        if handle.is_null() {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        // SAFETY: successful CreateMutexW returns an owned handle.
        let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
        if status == ERROR_ALREADY_EXISTS {
            // The duplicate is dropped; never keep another instance alive.
            return Ok(None);
        }
        Ok(Some(Self { _handle: handle }))
    }
}

/// Launch a bundled executable without inheriting handles or opening a console.
pub fn launch_sibling(root: &std::path::Path, filename: &str, args: &[&str]) -> io::Result<()> {
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
    let mut parts = std::path::Path::new(filename).components();
    if !root.is_absolute()
        || !matches!(parts.next(), Some(std::path::Component::Normal(_)))
        || parts.next().is_some()
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    std::process::Command::new(root.join(filename))
        .args(args)
        .current_dir(root)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()?;
    Ok(())
}

#[cfg(feature = "renderer-supervisor")]
mod renderer;
#[cfg(feature = "renderer-supervisor")]
pub use renderer::RendererProcess;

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

/// Terminal Services session of the current process, for session-local diagnostics.
pub fn session_id() -> io::Result<u32> {
    use windows_sys::Win32::System::{
        RemoteDesktop::ProcessIdToSessionId, Threading::GetCurrentProcessId,
    };
    let mut id = 0;
    // SAFETY: the output points to valid storage and the process ID is current.
    if unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut id) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(id)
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
    use windows_sys::Win32::System::Com::COINIT_MULTITHREADED;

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
        for name in [&[][..], &[0], &[1, 0], &[1, 0, 2, 0]] {
            assert_eq!(
                NamedMutex::try_create(name).err().unwrap().kind(),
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
        .collect();
        let acquire = || NamedMutex::try_create(&name).unwrap();
        let first = acquire().unwrap();
        assert!(acquire().is_none());
        assert!(NamedMutex::exists(&name).unwrap());
        drop(first);
        assert!(!NamedMutex::exists(&name).unwrap());
        assert!(acquire().is_some());
    }
    #[test]
    fn presence_guard_does_not_acquire_thread_ownership() {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
        use windows_sys::Win32::System::Threading::{
            MUTEX_MODIFY_STATE, ReleaseMutex, WaitForSingleObject,
        };
        let name: Vec<u16> = format!("Local\\WeaselPresenceTest-{}", std::process::id())
            .encode_utf16()
            .collect();
        let first = NamedMutex::try_create(&name).unwrap().unwrap();
        let terminated = terminated_name(&name).unwrap();
        std::thread::spawn(move || {
            // SAFETY: this is the isolated named fixture; query and acquire only here.
            let raw = unsafe {
                OpenMutexW(
                    SYNCHRONIZATION_SYNCHRONIZE | MUTEX_MODIFY_STATE,
                    0,
                    terminated.as_ptr(),
                )
            };
            assert!(!raw.is_null());
            // SAFETY: OpenMutexW returned a new owned handle.
            let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
            // SAFETY: the owned mutex handle is live through the nonblocking wait.
            let result = unsafe { WaitForSingleObject(handle.as_raw_handle(), 0) };
            assert_eq!(result, WAIT_OBJECT_0);
            // SAFETY: this same thread acquired the mutex above.
            assert_ne!(unsafe { ReleaseMutex(handle.as_raw_handle()) }, 0);
        })
        .join()
        .unwrap();
        assert!(NamedMutex::exists(&name).unwrap());
        drop(first);
        assert!(!NamedMutex::exists(&name).unwrap());
    }
}
