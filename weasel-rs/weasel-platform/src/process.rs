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

/// Own the renderer for the lifetime of the server, including abrupt exit.
#[cfg(feature = "renderer-supervisor")]
pub struct RendererProcess {
    _job: OwnedHandle,
    child: std::process::Child,
}
#[cfg(feature = "renderer-supervisor")]
impl RendererProcess {
    pub fn start(
        root: &std::path::Path,
        render_mode: u8,
        priority: weasel_core::render_backend::RendererPriority,
    ) -> io::Result<Self> {
        use std::os::windows::{io::AsRawHandle, process::CommandExt};
        use windows_sys::Win32::System::{JobObjects::*, Threading::CREATE_NO_WINDOW};
        let exe = root.join("weasel-renderer.exe");
        if !root.is_absolute() || !exe.is_file() {
            return Err(io::ErrorKind::NotFound.into());
        }
        // SAFETY: new job, no inheritable handle or external name.
        let raw = unsafe { CreateJobObjectW(null(), null()) };
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: successful job creation transfers one owned handle.
        let job = unsafe { OwnedHandle::from_raw_handle(raw) };
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: job and initialized limit structure are live during synchronous call.
        if unsafe {
            SetInformationJobObject(
                job.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                std::ptr::from_ref(&limits).cast(),
                std::mem::size_of_val(&limits) as u32,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        let mut child = std::process::Command::new(exe)
            .arg("--managed")
            .arg(render_mode.to_string())
            .arg(priority.as_config())
            .current_dir(root)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()?;
        // SAFETY: both process and job are owned handles.
        if unsafe { AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) } == 0 {
            let error = io::Error::last_os_error();
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        Ok(Self { _job: job, child })
    }
}
#[cfg(feature = "renderer-supervisor")]
impl Drop for RendererProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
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
