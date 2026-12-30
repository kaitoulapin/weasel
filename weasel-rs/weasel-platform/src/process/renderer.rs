use std::{
    io,
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::Path,
    process::{Child, Command},
    ptr::null,
    sync::{Arc, Mutex},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use weasel_core::render_backend::{RendererPriority, decode_independent_mode};
use windows_sys::Win32::{
    Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::{
        JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        },
        Threading::{
            CREATE_NO_WINDOW, CreateEventW, INFINITE, ResetEvent, SetEvent, WaitForMultipleObjects,
            WaitForSingleObject,
        },
    },
};

const INITIAL_DELAY: Duration = Duration::from_millis(250);
const MAX_DELAY: Duration = Duration::from_secs(8);
const STABLE_UPTIME: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Preferences {
    mode: u8,
    priority: RendererPriority,
}
impl Preferences {
    fn enabled(self) -> bool {
        decode_independent_mode(self.mode).is_some()
    }
    fn requires_restart(self, next: Self) -> bool {
        if !self.enabled() && !next.enabled() {
            return false;
        }
        decode_independent_mode(self.mode).map(|(backend, _)| backend)
            != decode_independent_mode(next.mode).map(|(backend, _)| backend)
            || weasel_core::render_backend::renderer_owned_mode(self.mode)
                != weasel_core::render_backend::renderer_owned_mode(next.mode)
            || self.priority != next.priority
    }
}

struct Control {
    stop: OwnedHandle,
    changed: OwnedHandle,
    preferences: Mutex<Preferences>,
}
impl Control {
    fn take_preferences(&self) -> io::Result<Preferences> {
        let preferences = self.preferences.lock().unwrap_or_else(|e| e.into_inner());
        // SAFETY: the manual-reset event is live. Clear while holding the
        // preference lock so a concurrent update cannot lose its notification.
        if unsafe { ResetEvent(self.changed.as_raw_handle()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(*preferences)
    }

    fn reconfigure(&self, next: Preferences) -> io::Result<()> {
        let mut current = self.preferences.lock().unwrap_or_else(|e| e.into_inner());
        let restart = current.requires_restart(next);
        // Even strict-only changes are remembered for subsequent restarts.
        *current = next;
        if restart {
            // SAFETY: owned event is live and worker handles the change asynchronously.
            if unsafe { SetEvent(self.changed.as_raw_handle()) } == 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
    }
}

/// A server-owned process supervisor. The kernel job kills the child if the
/// server exits abruptly; the stop event prevents respawn during normal exit.
pub struct RendererProcess {
    control: Arc<Control>,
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
        let root = root.to_owned();
        Self::start_with(
            Preferences {
                mode: render_mode,
                priority,
            },
            move |preferences, job| {
                let mut command = Command::new(&exe);
                command
                    .arg("--managed")
                    .arg(preferences.mode.to_string())
                    .arg(preferences.priority.as_config())
                    .current_dir(&root);
                spawn_in_job(&mut command, job)
            },
            log,
        )
    }

    #[cfg(all(
        test,
        feature = "independent-renderer",
        feature = "independent-presenter"
    ))]
    pub(crate) fn start_fixture(
        mode: u8,
        mut command: impl FnMut(u8, RendererPriority) -> Command + Send + 'static,
    ) -> io::Result<Self> {
        Self::start_with(
            Preferences {
                mode,
                priority: RendererPriority::AboveNormal,
            },
            move |preferences, job| {
                spawn_in_job(&mut command(preferences.mode, preferences.priority), job)
            },
            |message| eprintln!("{message}"),
        )
    }

    fn start_with(
        preferences: Preferences,
        spawn: impl FnMut(Preferences, &OwnedHandle) -> io::Result<Child> + Send + 'static,
        log: fn(&str),
    ) -> io::Result<Self> {
        let job = new_job()?;
        let control = Arc::new(Control {
            stop: new_event()?,
            changed: new_event()?,
            preferences: Mutex::new(preferences),
        });
        let worker_control = Arc::clone(&control);
        let worker = thread::Builder::new()
            .name("weasel-renderer-supervisor".into())
            .spawn(move || {
                if let Err(error) = supervise(spawn, &job, &worker_control, log) {
                    log(&format!("independent renderer supervisor: {error}"));
                }
            })?;
        Ok(Self {
            control,
            worker: Some(worker),
        })
    }

    /// Publish a preference change without waiting for device shutdown,
    /// an IPC connection, or a new process to launch on the caller's thread.
    pub fn reconfigure(&self, mode: u8, priority: RendererPriority) -> io::Result<()> {
        self.control.reconfigure(Preferences { mode, priority })
    }
}

impl Drop for RendererProcess {
    fn drop(&mut self) {
        // SAFETY: the event is live and remains owned until the worker joins.
        unsafe { SetEvent(self.control.stop.as_raw_handle()) };
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn new_event() -> io::Result<OwnedHandle> {
    // SAFETY: create an unnamed, noninheritable manual-reset event.
    let raw = unsafe { CreateEventW(null(), 1, 0, null()) };
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: successful creation transfers the event handle.
    Ok(unsafe { OwnedHandle::from_raw_handle(raw) })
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
    let mut child = command.creation_flags(CREATE_NO_WINDOW).spawn()?;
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

fn stopped(stop: &OwnedHandle) -> io::Result<bool> {
    // SAFETY: event handle is live; nonblocking check.
    match unsafe { WaitForSingleObject(stop.as_raw_handle(), 0) } {
        WAIT_OBJECT_0 => Ok(true),
        WAIT_TIMEOUT => Ok(false),
        _ => Err(io::Error::last_os_error()),
    }
}

enum Wake {
    Stop,
    Changed,
    Exited,
    Timeout,
}
fn wait(control: &Control, child: Option<&Child>, timeout: u32) -> io::Result<Wake> {
    // Put shutdown first, then reconfiguration, then the child.
    let handles = [
        control.stop.as_raw_handle(),
        control.changed.as_raw_handle(),
        child.map_or(std::ptr::null_mut(), AsRawHandle::as_raw_handle),
    ];
    let count = if child.is_some() { 3 } else { 2 };
    // SAFETY: the first count handles are all live for the duration of the wait.
    let result = unsafe { WaitForMultipleObjects(count, handles.as_ptr(), 0, timeout) };
    match result {
        WAIT_OBJECT_0 => Ok(Wake::Stop),
        status if status == WAIT_OBJECT_0 + 1 => Ok(Wake::Changed),
        status if status == WAIT_OBJECT_0 + 2 && child.is_some() => Ok(Wake::Exited),
        WAIT_TIMEOUT => Ok(Wake::Timeout),
        _ => Err(io::Error::last_os_error()),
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
    mut spawn: impl FnMut(Preferences, &OwnedHandle) -> io::Result<Child>,
    job: &OwnedHandle,
    control: &Control,
    log: fn(&str),
) -> io::Result<()> {
    let mut delay = INITIAL_DELAY;
    while !stopped(&control.stop)? {
        let preferences = control.take_preferences()?;
        // Keep the supervisor alive so a hot enable can start the renderer,
        // but do not create a child (or retry timer) in legacy mode.
        if !preferences.enabled() {
            delay = INITIAL_DELAY;
            match wait(control, None, INFINITE)? {
                Wake::Stop => return Ok(()),
                Wake::Changed => continue,
                _ => return Err(io::Error::other("unexpected disabled renderer wake")),
            }
        }
        let started = Instant::now();
        match spawn(preferences, job) {
            Ok(mut child) => match wait(control, Some(&child), INFINITE) {
                Ok(Wake::Stop) => {
                    terminate(&mut child);
                    return Ok(());
                }
                Ok(Wake::Changed) => {
                    terminate(&mut child);
                    log("independent renderer preferences changed; stopping old renderer");
                    delay = INITIAL_DELAY;
                    continue;
                }
                Ok(Wake::Exited) => {
                    let id = child.id();
                    let status = child.wait()?;
                    log(&format!(
                        "independent renderer {id} exited ({status}); restarting"
                    ));
                }
                Ok(Wake::Timeout) => {
                    terminate(&mut child);
                    return Err(io::Error::other("unexpected renderer wait timeout"));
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
        // Healthy processes never poll. Backoff can also be interrupted by
        // a preference change, not just by server shutdown.
        match wait(control, None, delay.as_millis() as u32)? {
            Wake::Stop => return Ok(()),
            Wake::Changed => delay = INITIAL_DELAY,
            Wake::Timeout => delay = next_delay(delay, uptime),
            Wake::Exited => return Err(io::Error::other("unexpected renderer exit without child")),
        }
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
        let launch = |mode| {
            let renderer = renderer.clone();
            let directory = root.path().to_owned();
            RendererProcess::start_with(
                Preferences {
                    mode,
                    priority: RendererPriority::AboveNormal,
                },
                move |preferences, job| {
                    let mut command = Command::new(&renderer);
                    command
                        .args([
                            "--fixture",
                            &nonce.to_string(),
                            &preferences.mode.to_string(),
                            preferences.priority.as_config(),
                        ])
                        .env("TEMP", &directory);
                    spawn_in_job(&mut command, job)
                },
                |message| eprintln!("{message}"),
            )
            .unwrap()
        };
        let supervisor = launch(0);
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

        // Initially off: keep the owner but never bind a renderer endpoint.
        thread::sleep(INITIAL_DELAY * 2);
        assert!(
            ClientOptions::new().open(&name).is_err(),
            "legacy startup launched renderer"
        );
        supervisor
            .reconfigure(1, RendererPriority::AboveNormal)
            .unwrap();
        let mut pid = wait_for_pid(0);
        supervisor.reconfigure(9, RendererPriority::Normal).unwrap();
        pid = wait_for_pid(pid);
        assert_eq!(crate::process::priority_class_name(pid), Some("normal"));
        // Strict fallback changes do not alter the selected device.
        supervisor
            .reconfigure(10, RendererPriority::Normal)
            .unwrap();
        thread::sleep(INITIAL_DELAY * 2);
        assert_eq!(wait_for_pid(0), pid);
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
            assert_eq!(crate::process::priority_class_name(pid), Some("normal"));
        }
        // Disable after a live connection; the actual child must exit and the
        // supervisor must stay idle until a new enable, including owned mode.
        for mode in [9, 25, 1] {
            let child = process(pid);
            supervisor.reconfigure(0, RendererPriority::Normal).unwrap();
            assert_eq!(
                // SAFETY: authenticated fixture child handle remains live.
                unsafe { WaitForSingleObject(child.as_raw_handle(), 5000) },
                WAIT_OBJECT_0
            );
            thread::sleep(INITIAL_DELAY * 2);
            assert!(
                ClientOptions::new().open(&name).is_err(),
                "disabled renderer respawned"
            );
            supervisor
                .reconfigure(mode, RendererPriority::Normal)
                .unwrap();
            pid = wait_for_pid(pid);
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
        let supervisor = launch(1);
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
    fn disabled_supervisor_waits_for_enable_and_never_retries_disabled_mode() {
        let (tx, rx) = std::sync::mpsc::channel();
        let supervisor = RendererProcess::start_with(
            Preferences {
                mode: 0,
                priority: RendererPriority::Normal,
            },
            move |prefs, _| {
                tx.send(prefs.mode).unwrap();
                Err(io::ErrorKind::NotFound.into())
            },
            |_| {},
        )
        .unwrap();
        // Preference changes while disabled do not schedule a child launch.
        supervisor
            .reconfigure(0, RendererPriority::AboveNormal)
            .unwrap();
        assert!(rx.recv_timeout(INITIAL_DELAY * 2).is_err());
        supervisor
            .reconfigure(9, RendererPriority::AboveNormal)
            .unwrap();
        assert_eq!(rx.recv_timeout(Duration::from_secs(10)).unwrap(), 9);
        supervisor
            .reconfigure(0, RendererPriority::AboveNormal)
            .unwrap();
        // The prior attempt may be in flight, but disabled mode must never
        // be spawned, including while the crash-loop backoff expires.
        while let Ok(mode) = rx.recv_timeout(INITIAL_DELAY * 2) {
            assert_eq!(mode, 9);
        }
        supervisor
            .reconfigure(25, RendererPriority::AboveNormal)
            .unwrap();
        assert_eq!(rx.recv_timeout(Duration::from_secs(10)).unwrap(), 25);
        drop(supervisor);
        assert!(rx.try_iter().all(|mode| mode == 25));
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
