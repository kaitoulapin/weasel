use std::{
    io,
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::Path,
    process::{Child, Command},
    ptr::null,
    sync::Arc,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use weasel_core::render_backend::RendererPriority;
use windows_sys::Win32::{
    Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::{
        JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        },
        Threading::{
            CREATE_NO_WINDOW, CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects,
            WaitForSingleObject,
        },
    },
};

const INITIAL_DELAY: Duration = Duration::from_millis(250);
const MAX_DELAY: Duration = Duration::from_secs(8);
const STABLE_UPTIME: Duration = Duration::from_secs(10);

/// A server-owned process supervisor. The kernel job kills the child if the
/// server exits abruptly; the stop event prevents respawn during normal exit.
pub struct RendererProcess {
    stop: Arc<OwnedHandle>,
    worker: Option<JoinHandle<()>>,
}

impl RendererProcess {
    pub fn start(
        root: &Path,
        render_mode: u8,
        priority: RendererPriority,
        log: fn(&str),
    ) -> io::Result<Self> {
        let exe = root.join("weasel-renderer.exe");
        if !root.is_absolute() || !exe.is_file() {
            return Err(io::ErrorKind::NotFound.into());
        }
        let mut command = Command::new(exe);
        command
            .arg("--managed")
            .arg(render_mode.to_string())
            .arg(priority.as_config())
            .current_dir(root);
        Self::start_command(command, log)
    }

    fn start_command(mut command: Command, log: fn(&str)) -> io::Result<Self> {
        let job = new_job()?;
        // SAFETY: create an unnamed, noninheritable manual-reset event.
        let raw = unsafe { CreateEventW(null(), 1, 0, null()) };
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: successful creation transfers the event handle.
        let stop = Arc::new(unsafe { OwnedHandle::from_raw_handle(raw) });
        command.creation_flags(CREATE_NO_WINDOW);
        let worker_stop = Arc::clone(&stop);
        let worker = thread::Builder::new()
            .name("weasel-renderer-supervisor".into())
            .spawn(move || {
                if let Err(error) = supervise(command, &job, &worker_stop, log) {
                    log(&format!("independent renderer supervisor: {error}"));
                }
            })?;
        Ok(Self {
            stop,
            worker: Some(worker),
        })
    }
}

impl Drop for RendererProcess {
    fn drop(&mut self) {
        // SAFETY: the event is live and remains owned until the worker joins.
        unsafe { SetEvent(self.stop.as_raw_handle()) };
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn new_job() -> io::Result<OwnedHandle> {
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
    Ok(job)
}

fn spawn_in_job(command: &mut Command, job: &OwnedHandle) -> io::Result<Child> {
    let mut child = command.spawn()?;
    // SAFETY: both process and job are owned handles.
    if unsafe { AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) } == 0 {
        let error = io::Error::last_os_error();
        terminate(&mut child);
        return Err(error);
    }
    Ok(child)
}

fn terminate(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

fn stopped(stop: &OwnedHandle, delay: Duration) -> io::Result<bool> {
    let timeout = delay.as_millis().try_into().unwrap_or(u32::MAX - 1);
    // SAFETY: event handle is live; timeout is bounded.
    match unsafe { WaitForSingleObject(stop.as_raw_handle(), timeout) } {
        WAIT_OBJECT_0 => Ok(true),
        WAIT_TIMEOUT => Ok(false),
        _ => Err(io::Error::last_os_error()),
    }
}

fn wait_child(child: &Child, stop: &OwnedHandle) -> io::Result<bool> {
    // Put shutdown first: if both objects are signaled, never restart.
    let handles = [stop.as_raw_handle(), child.as_raw_handle()];
    // SAFETY: both handles are live for the whole wait.
    let result =
        unsafe { WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 0, INFINITE) };
    if result == WAIT_OBJECT_0 {
        Ok(true)
    } else if result == WAIT_OBJECT_0 + 1 {
        Ok(false)
    } else {
        Err(io::Error::last_os_error())
    }
}

fn next_delay(previous: Duration, uptime: Duration) -> Duration {
    if uptime >= STABLE_UPTIME {
        INITIAL_DELAY
    } else {
        (previous * 2).min(MAX_DELAY)
    }
}

fn supervise(
    mut command: Command,
    job: &OwnedHandle,
    stop: &OwnedHandle,
    log: fn(&str),
) -> io::Result<()> {
    let mut delay = INITIAL_DELAY;
    while !stopped(stop, Duration::ZERO)? {
        let started = Instant::now();
        match spawn_in_job(&mut command, job) {
            Ok(mut child) => match wait_child(&child, stop) {
                Ok(true) => {
                    terminate(&mut child);
                    return Ok(());
                }
                Ok(false) => {
                    let status = child.wait()?;
                    log(&format!(
                        "independent renderer {} exited ({status}); restarting",
                        child.id()
                    ));
                }
                Err(error) => {
                    terminate(&mut child);
                    return Err(error);
                }
            },
            Err(error) => log(&format!(
                "independent renderer launch failed: {error}; retrying"
            )),
        }
        let uptime = started.elapsed();
        if uptime >= STABLE_UPTIME {
            delay = INITIAL_DELAY;
        }
        // No polling while the renderer is healthy. A cancellable capped
        // backoff prevents a broken executable from spinning up continuously.
        if stopped(stop, delay)? {
            return Ok(());
        }
        delay = next_delay(delay, uptime);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "independent-renderer")]
    #[test]
    #[ignore = "starts an isolated actual renderer executable"]
    fn renderer_restarts_without_input_and_stops_with_owner() {
        use tokio::net::windows::named_pipe::ClientOptions;
        use windows_sys::Win32::System::{
            Pipes::GetNamedPipeServerProcessId,
            Threading::{
                OpenProcess, PROCESS_TERMINATE, SYNCHRONIZATION_SYNCHRONIZE, TerminateProcess,
            },
        };

        fn process(pid: u32) -> OwnedHandle {
            // SAFETY: PID obtained from our unique fixture pipe.
            let raw =
                unsafe { OpenProcess(PROCESS_TERMINATE | SYNCHRONIZATION_SYNCHRONIZE, 0, pid) };
            assert!(
                !raw.is_null(),
                "open fixture process: {}",
                io::Error::last_os_error()
            );
            // SAFETY: successful OpenProcess returns one owned handle.
            unsafe { OwnedHandle::from_raw_handle(raw) }
        }

        let renderer =
            std::env::var_os("WEASEL_RENDERER_TEST_EXE").expect("set staged renderer path");
        let root = tempfile::tempdir().unwrap();
        let nonce = u64::from(std::process::id()) * 100 + 83;
        let name = format!(
            "{}-fixture-{nonce}",
            crate::graphics::independent::endpoint_name().unwrap()
        );
        let launch = || {
            let mut command = Command::new(&renderer);
            command
                .args(["--fixture", &nonce.to_string(), "1", "above_normal"])
                .env("TEMP", root.path());
            RendererProcess::start_command(command, |message| eprintln!("{message}")).unwrap()
        };
        let supervisor = launch();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let _enter = runtime.enter();
        let wait_for_pid = |previous: u32| {
            let deadline = Instant::now() + Duration::from_secs(15);
            loop {
                if let Ok(pipe) = ClientOptions::new().open(&name) {
                    let mut pid = 0;
                    assert_ne!(
                        // SAFETY: kernel query on our live fixture pipe.
                        unsafe { GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut pid) },
                        0
                    );
                    if pid != 0 && pid != previous {
                        return pid;
                    }
                }
                assert!(Instant::now() < deadline, "renderer did not restart");
                thread::sleep(Duration::from_millis(10));
            }
        };

        let mut pid = wait_for_pid(0);
        for _ in 0..2 {
            let child = process(pid);
            // SAFETY: terminate only the authenticated isolated test child.
            assert_ne!(unsafe { TerminateProcess(child.as_raw_handle(), 1) }, 0);
            assert_eq!(
                // SAFETY: the owned child handle remains live through the wait.
                unsafe { WaitForSingleObject(child.as_raw_handle(), 5000) },
                WAIT_OBJECT_0
            );
            // No candidate frames, TSF, or server input are needed to restart.
            pid = wait_for_pid(pid);
            assert_eq!(
                crate::process::priority_class_name(pid),
                Some("above_normal")
            );
        }
        let child = process(pid);
        drop(supervisor);
        assert_eq!(
            // SAFETY: the owner has joined and the child process handle is live.
            unsafe { WaitForSingleObject(child.as_raw_handle(), 5000) },
            WAIT_OBJECT_0
        );
        thread::sleep(INITIAL_DELAY * 5);
        assert!(
            ClientOptions::new().open(&name).is_err(),
            "shutdown must not respawn"
        );

        // Kill during shutdown as well: neither a queued exit signal nor a
        // pending retry may launch a new process after the owner is dropped.
        let supervisor = launch();
        let pid = wait_for_pid(0);
        let child = process(pid);
        // SAFETY: this handle identifies the new isolated fixture child.
        assert_ne!(unsafe { TerminateProcess(child.as_raw_handle(), 1) }, 0);
        drop(supervisor);
        thread::sleep(INITIAL_DELAY * 5);
        assert!(
            ClientOptions::new().open(&name).is_err(),
            "crash during shutdown must not respawn"
        );
    }
    #[test]
    fn crash_loop_backoff_is_bounded_and_recovers_after_stable_run() {
        let mut delay = INITIAL_DELAY;
        for _ in 0..20 {
            delay = next_delay(delay, Duration::ZERO);
        }
        assert_eq!(delay, MAX_DELAY);
        assert_eq!(next_delay(delay, STABLE_UPTIME), INITIAL_DELAY);
    }
}
