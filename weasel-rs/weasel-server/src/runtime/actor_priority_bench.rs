//! Opt-in CPU contention benchmark. Uses a disposable profile selected by the
//! caller, not the installed input service or the active user database.
use super::actor::{Actor, ActorHandle};
use std::{
    hint::black_box,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use std::{
    io,
    thread::{self, JoinHandle},
};
use weasel_engine::{EngineProfile, Frontend, KeyEvent, ServiceState, SessionCommand};
use weasel_ipc::{Command, ReplyHeader, RequestHeader, client::HeaderClient, server};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentThread, GetProcessAffinityMask, GetThreadPriority, GetThreadTimes,
    SetProcessAffinityMask, SetThreadPriority, THREAD_PRIORITY_NORMAL,
};

struct Affinity(usize);
impl Affinity {
    fn limit() -> Self {
        let mut original = 0;
        let mut system = 0;
        // SAFETY: only this standalone test process, and output masks are valid.
        unsafe {
            assert_ne!(
                GetProcessAffinityMask(GetCurrentProcess(), &mut original, &mut system),
                0
            );
            let first = 1usize << original.trailing_zeros();
            let remaining = original & !first;
            let second = if remaining == 0 {
                0
            } else {
                1usize << (usize::BITS - 1 - remaining.leading_zeros())
            };
            assert_ne!(
                SetProcessAffinityMask(GetCurrentProcess(), first | second),
                0
            );
            println!("affinity_mask={:#x}", first | second);
        }
        Self(original)
    }
}
impl Drop for Affinity {
    fn drop(&mut self) {
        // SAFETY: restore the test process affinity, not the desktop service.
        unsafe {
            SetProcessAffinityMask(GetCurrentProcess(), self.0);
        }
    }
}
struct Load {
    stop: Arc<AtomicBool>,
    workers: Vec<JoinHandle<()>>,
}
impl Load {
    fn start(count: usize) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let workers = (0..count)
            .map(|index| {
                let stop = stop.clone();
                thread::spawn(move || {
                    let mut x = index as u64 + 1;
                    while !stop.load(Ordering::Relaxed) {
                        for _ in 0..4096 {
                            x ^= x << 13;
                            x ^= x >> 7;
                            x ^= x << 17;
                            black_box(x);
                        }
                    }
                })
            })
            .collect();
        Self { stop, workers }
    }
}
impl Drop for Load {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for worker in self.workers.drain(..) {
            worker.join().unwrap();
        }
    }
}
fn cpu_time_100ns() -> u64 {
    use windows_sys::Win32::Foundation::FILETIME;
    let [mut create, mut exit, mut kernel, mut user] = [FILETIME::default(); 4];
    assert_ne!(
        // SAFETY: the current-thread pseudo-handle and output buffers are valid.
        unsafe {
            GetThreadTimes(
                GetCurrentThread(),
                &mut create,
                &mut exit,
                &mut kernel,
                &mut user,
            )
        },
        0
    );
    let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
    ticks(kernel) + ticks(user)
}
struct PipeRun {
    stop: Arc<server::Cancellation>,
    worker: Option<JoinHandle<io::Result<()>>>,
    client: HeaderClient,
    samples: std::sync::mpsc::Receiver<(Instant, Instant, Instant, Instant, Instant, u64)>,
    boost_reply: Arc<AtomicBool>,
}
impl PipeRun {
    fn new(actor: ActorHandle<Frontend>, session: u32) -> Self {
        let name: Vec<u16> = format!(r"\\.\pipe\WeaselActorPriorityBench-{}", std::process::id())
            .encode_utf16()
            .collect();
        let stop = Arc::new(server::Cancellation::new().unwrap());
        let worker_stop = stop.clone();
        let worker_name = name.clone();
        let boost_reply = Arc::new(AtomicBool::new(false));
        let worker_boost = boost_reply.clone();
        let (tx, samples) = std::sync::mpsc::channel();
        let worker = thread::spawn(move || {
            server::listen(&worker_name, false, &worker_stop, |frame, reply| {
                // Acknowledging Echo proves the worker is scheduled, without
                // entering the engine actor or adding a key timing sample.
                match frame.header.command() {
                    Some(Command::Echo) if frame.header.session_id == session => {
                        return reply.send(ReplyHeader(session));
                    }
                    Some(Command::ProcessKeyEvent) => {}
                    _ => return Err(io::ErrorKind::InvalidData.into()),
                }
                let received = Instant::now();
                let _reply_priority = worker_boost
                    .load(Ordering::Relaxed)
                    .then(|| weasel_platform::process::InputPriorityGuard::acquire().unwrap());
                let id = frame.header.session_id;
                let key = frame.header.parameter as u16;
                let (handled, started, finished, cpu) = actor.call(move |f| {
                    let started = Instant::now();
                    let cpu_start = cpu_time_100ns();
                    let (handled, response) = f.command(
                        id,
                        SessionCommand::Key(KeyEvent {
                            code: key,
                            modifiers: 0,
                        }),
                    );
                    assert!(response.is_some());
                    f.drain_effects();
                    (
                        handled,
                        started,
                        Instant::now(),
                        cpu_time_100ns().saturating_sub(cpu_start) / 10,
                    )
                })?;
                // Header-only fixture: the production frontend has already built
                // its full response, but this client measures the reply boundary.
                let reply_ready = Instant::now();
                reply.send(ReplyHeader(u32::from(handled)))?;
                let written = Instant::now();
                let _ = tx.send((received, started, finished, reply_ready, written, cpu));
                Ok(())
            })
        });
        let started = Instant::now();
        let mut client = loop {
            match HeaderClient::connect_with_timeout(&name, Duration::from_secs(5)) {
                Ok(client) => break client,
                Err(_) if started.elapsed() < Duration::from_secs(2) => {
                    thread::sleep(Duration::from_millis(10))
                }
                Err(error) => {
                    stop.signal();
                    worker.join().unwrap().unwrap();
                    panic!("benchmark pipe: {error}");
                }
            }
        };
        match client.send(RequestHeader::new(Command::Echo, 0, session)) {
            Ok(ReplyHeader(id)) if id == session => {}
            result => {
                stop.signal();
                worker.join().unwrap().unwrap();
                panic!("benchmark pipe handshake: {result:?}");
            }
        }
        Self {
            stop,
            worker: Some(worker),
            client,
            samples,
            boost_reply,
        }
    }
    fn key(&mut self, id: u32, key: u8) -> [u128; 8] {
        let start = Instant::now();
        self.client
            .send(RequestHeader::new(
                Command::ProcessKeyEvent,
                u32::from(key),
                id,
            ))
            .unwrap();
        let end = Instant::now();
        let (received, actor_start, actor_end, ready, written, cpu) =
            self.samples.recv_timeout(Duration::from_secs(5)).unwrap();
        [
            end.duration_since(start).as_micros(),
            received.duration_since(start).as_micros(),
            actor_start.duration_since(received).as_micros(),
            actor_end.duration_since(actor_start).as_micros(),
            end.saturating_duration_since(actor_end).as_micros(),
            u128::from(cpu),
            ready.duration_since(actor_end).as_micros(),
            end.saturating_duration_since(written).as_micros(),
        ]
    }
}
impl Drop for PipeRun {
    fn drop(&mut self) {
        self.stop.signal();
        if let Some(worker) = self.worker.take() {
            worker.join().unwrap().unwrap();
        }
    }
}
fn summarize(label: &str, kind: &str, values: &mut [u128]) {
    values.sort_unstable();
    let percentile = |p: usize| values[(values.len() * p).div_ceil(100).saturating_sub(1)];
    println!(
        "{label},{kind},n={},p50_us={},p95_us={},p99_us={},max_us={},over_500ms={}",
        values.len(),
        percentile(50),
        percentile(95),
        percentile(99),
        values[values.len() - 1],
        values.iter().filter(|&&v| v >= 500_000).count()
    );
}
// Exercise the benchmark's measurement boundaries through the actual native
// client, without involving Rime or relying on CPU contention to cause a
// timeout. The first cold Echo and first key are left unanswered until disconnect.
fn verify_native_measurement_contract(client: &std::ffi::OsStr) {
    use std::sync::Mutex;
    let name = format!(
        r"\\.\pipe\WeaselActorPriorityContract-{}",
        std::process::id()
    );
    let wide: Vec<u16> = name.encode_utf16().collect();
    let stop = Arc::new(server::Cancellation::new().unwrap());
    let worker_stop = stop.clone();
    let first_echo = Arc::new(AtomicBool::new(true));
    let first_key = Arc::new(AtomicBool::new(true));
    let reject_echo = Arc::new(AtomicBool::new(false));
    let reject_reconnect = Arc::new(AtomicBool::new(false));
    let events = Arc::new(Mutex::new(Vec::new()));
    let worker_first_echo = first_echo.clone();
    let worker_first = first_key.clone();
    let worker_reject = reject_echo.clone();
    let worker_reject_reconnect = reject_reconnect.clone();
    let worker_events = events.clone();
    let worker = thread::spawn(move || {
        server::listen(&wide, false, &worker_stop, |frame, reply| {
            let command = frame.header.command().unwrap();
            worker_events
                .lock()
                .unwrap()
                .push((command, frame.header.parameter));
            let withhold = match command {
                Command::Echo => worker_first_echo.swap(false, Ordering::Relaxed),
                Command::ProcessKeyEvent => worker_first.swap(false, Ordering::Relaxed),
                _ => false,
            };
            if withhold {
                let peer = reply.peer_probe();
                let start = Instant::now();
                while peer.connected()
                    && !worker_stop.requested()
                    && start.elapsed() < Duration::from_secs(5)
                {
                    thread::sleep(Duration::from_millis(5));
                }
                return Err(io::ErrorKind::TimedOut.into());
            }
            match command {
                Command::Echo => {
                    let reject = worker_reject.load(Ordering::Relaxed)
                        || (worker_reject_reconnect.load(Ordering::Relaxed)
                            && !worker_first.load(Ordering::Relaxed));
                    reply.send(ReplyHeader(if reject {
                        0
                    } else {
                        frame.header.session_id
                    }))
                }

                Command::ProcessKeyEvent => reply.send(ReplyHeader(1)),
                _ => Err(io::ErrorKind::InvalidData.into()),
            }
        })
    });

    // Probe listener readiness only; the native client's own connection
    // and Echo are still measured separately.
    let result = (|| -> io::Result<_> {
        let wide: Vec<u16> = name.encode_utf16().collect();
        let started = Instant::now();
        loop {
            match HeaderClient::connect_with_timeout(&wide, Duration::from_secs(1)) {
                Ok(ready) => {
                    drop(ready);
                    break;
                }
                Err(_) if started.elapsed() < Duration::from_secs(2) => {
                    thread::sleep(Duration::from_millis(10));
                }
                Err(error) => return Err(error),
            }
        }
        let run = |cold_samples| {
            std::process::Command::new(client)
                .args([name.as_str(), "7", "2", cold_samples])
                .output()
        };
        let recovered = run("3")?;
        reject_echo.store(true, Ordering::Relaxed);
        let cold_failed = run("1")?;
        reject_echo.store(false, Ordering::Relaxed);
        first_key.store(true, Ordering::Relaxed);
        reject_reconnect.store(true, Ordering::Relaxed);
        let reconnect_failed = run("1")?;
        Ok((recovered, cold_failed, reconnect_failed))
    })();
    stop.signal();
    worker.join().unwrap().unwrap();
    let (recovered, cold_failed, reconnect_failed) = result.unwrap();
    let assert_report = |output: &std::process::Output,
                         success: bool,
                         attempted: usize,
                         metrics: &[(&str, usize, usize, usize)]| {
        let report = String::from_utf8_lossy(&output.stdout);
        assert_eq!(output.status.success(), success, "{report}");
        let metric = |label: &str, count: usize, timeouts: usize, errors: usize| {
            let row = report
                .lines()
                .find(|line| line.starts_with(&format!("{label},n={count},")))
                .unwrap_or_else(|| panic!("missing {label}: {report}"));
            assert!(
                row.contains(&format!(",timeouts={timeouts},errors={errors},")),
                "{row}"
            );
        };
        for &(label, count, timeouts, errors) in metrics {
            metric(label, count, timeouts, errors);
        }
        assert!(
            report.contains(&format!(
                "native_result,expected=2,attempted={attempted},complete={success}"
            )),
            "{report}"
        );
    };
    assert_report(
        &recovered,
        true,
        2,
        &[
            ("native_cold", 3, 1, 0),
            ("native_warmup", 1, 0, 0),
            ("native_reconnect", 1, 0, 0),
            ("native_key", 2, 1, 0),
        ],
    );
    assert_report(
        &cold_failed,
        false,
        0,
        &[
            ("native_cold", 1, 0, 1),
            ("native_warmup", 1, 0, 1),
            ("native_reconnect", 0, 0, 0),
            ("native_key", 0, 0, 0),
        ],
    );
    assert_report(
        &reconnect_failed,
        false,
        1,
        &[
            ("native_cold", 1, 0, 0),
            ("native_warmup", 1, 0, 0),
            ("native_reconnect", 1, 0, 1),
            ("native_key", 1, 1, 0),
        ],
    );
    assert_eq!(
        *events.lock().unwrap(),
        [
            (Command::Echo, 0),
            (Command::Echo, 0),
            (Command::Echo, 0),
            (Command::Echo, 0),
            (Command::ProcessKeyEvent, u32::from(b'n')),
            (Command::Echo, 0),
            (Command::ProcessKeyEvent, u32::from(b'i')),
            (Command::Echo, 0),
            (Command::Echo, 0),
            (Command::Echo, 0),
            (Command::Echo, 0),
            (Command::ProcessKeyEvent, u32::from(b'n')),
            (Command::Echo, 0),
        ]
    );
    println!(
        "native measurement contract: cold, reconnect, failed handshake and no replay verified"
    );
}

// Optional adversarial diagnostic output in the same constrained process
// as the native IPC benchmark. Never enabled by normal production or CI.
struct LoggingPressure {
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    _logging: weasel_platform::logging::Guard,
}

impl LoggingPressure {
    fn start(root: &std::path::Path, mode: &str) -> Self {
        let logging =
            weasel_platform::logging::start_in(weasel_platform::logging::Role::Server, root)
                .unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let running = stop.clone();
        let worker = if mode == "idle" {
            None
        } else {
            let (batch, pause) = if mode == "normal" { (1, 100) } else { (64, 10) };
            Some(thread::spawn(move || {
                while !running.load(Ordering::Acquire) {
                    for _ in 0..batch {
                        weasel_platform::logging::event(
                            "benchmark",
                            "synthetic concurrent diagnostic event",
                        );
                    }
                    thread::sleep(Duration::from_millis(pause));
                }
            }))
        };
        println!("logging_pressure={mode}");
        Self {
            stop,
            worker,
            _logging: logging,
        }
    }
}
impl Drop for LoggingPressure {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            worker.join().unwrap();
        }
    }
}

#[test]
#[ignore = "opt-in isolated CPU contention benchmark; requires WEASEL_BENCH_SHARED and WEASEL_BENCH_USER disposable profile"]
fn input_actor_priority_under_contention() {
    let shared = std::env::var("WEASEL_BENCH_SHARED").unwrap();
    let user = std::env::var("WEASEL_BENCH_USER").unwrap();
    let log = std::env::var("WEASEL_BENCH_LOG").unwrap();
    let _affinity = Affinity::limit();
    if let Some(client) = std::env::var_os("WEASEL_BENCH_NATIVE_CLIENT") {
        verify_native_measurement_contract(&client);
    }
    let _logging_pressure = std::env::var("WEASEL_BENCH_LOGGING")
        .ok()
        .map(|mode| LoggingPressure::start(std::path::Path::new(&log), &mode));
    let profile = EngineProfile {
        shared,
        user,
        log,
        distribution_name: "Actor benchmark".into(),
        distribution_code: "Weasel".into(),
        version: "0.18.0".into(),
    };
    let actor = Actor::spawn("bench-engine", move || {
        let mut frontend =
            Frontend::prepare(profile, std::process::id(), [0; 9], Default::default())
                .map_err(io::Error::other)?;
        frontend.initialize(false, false, false);
        assert_eq!(frontend.state(), ServiceState::Ready);
        frontend.drain_effects();
        Ok(frontend)
    })
    .unwrap();
    let handle = actor.handle();
    // Warm all shared read-only pages before comparing priority levels.
    let session = handle
        .call(|f| f.create_session(c"bench.exe").unwrap().0.get())
        .unwrap();
    for key in b"nihaoshijie " {
        let key = *key;
        handle
            .call(move |f| {
                f.command(
                    session,
                    SessionCommand::Key(KeyEvent {
                        code: u16::from(key),
                        modifiers: 0,
                    }),
                );
                f.drain_effects();
            })
            .unwrap();
    }
    let mut pipe = PipeRun::new(handle.clone(), session);
    let cases = [
        ("idle-normal", 0, false),
        ("load-normal-a", 12, false),
        ("load-above-a", 12, true),
        ("load-normal-b", 12, false),
        ("load-above-b", 12, true),
        ("stress-normal", 32, false),
        ("stress-above", 32, true),
        ("stress-above-plus-reply", 32, true),
    ];
    let extended = std::env::var_os("WEASEL_BENCH_EXTENDED").is_some();
    let sample_count = std::env::var("WEASEL_BENCH_SAMPLES")
        .map(|value| value.parse::<usize>().expect("positive sample count"))
        .unwrap_or(if extended { 2000 } else { 160 });
    assert!(sample_count > 0);
    let cold_samples = std::env::var("WEASEL_BENCH_COLD_SAMPLES")
        .map(|value| value.parse::<usize>().expect("positive cold sample count"))
        .unwrap_or(12);
    assert!(cold_samples > 0);
    let mut native_failures = Vec::new();
    for (label, load, above) in cases {
        if extended && (!above || label == "load-above-b") {
            continue;
        }
        pipe.boost_reply
            .store(label == "stress-above-plus-reply", Ordering::Relaxed);
        let actual = handle
            .call(move |_| {
                if above {
                    weasel_platform::process::prioritize_current_input_thread().unwrap();
                } else {
                    // SAFETY: modifies only the isolated worker's current thread.
                    assert_ne!(
                        // SAFETY: modifies only the isolated worker current thread.
                        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_NORMAL) },
                        0
                    );
                }
                // SAFETY: current thread pseudo-handle is valid.
                unsafe { GetThreadPriority(GetCurrentThread()) }
            })
            .unwrap();
        println!("{label},threads={load},actor_priority={actual}");
        let _load = Load::start(load);
        thread::sleep(Duration::from_millis(250));
        if let Some(client) = std::env::var_os("WEASEL_BENCH_NATIVE_CLIENT") {
            let name = format!(r"\\.\pipe\WeaselActorPriorityBench-{}", std::process::id());
            let output = std::process::Command::new(client)
                .args([
                    name,
                    session.to_string(),
                    sample_count.to_string(),
                    cold_samples.to_string(),
                ])
                .output()
                .unwrap();
            for line in String::from_utf8_lossy(&output.stdout).lines() {
                println!("{label},{line}");
            }
            if !output.status.success() {
                eprintln!(
                    "{label},native_client_failed={},{}",
                    output.status,
                    String::from_utf8_lossy(&output.stderr)
                );
                native_failures.push(label);
            }
            for _ in pipe.samples.try_iter() {}
            continue;
        }
        let mut stages = [const { Vec::new() }; 8];
        let mut opens = Vec::with_capacity(12);
        for key in b"nihaoshijieshijian "
            .iter()
            .copied()
            .cycle()
            .take(sample_count)
        {
            let sample = pipe.key(session, key);
            if sample[0] >= 500_000 {
                println!("{label},tail_us={:?}", sample);
            }
            for (stage, elapsed) in stages.iter_mut().zip(sample) {
                stage.push(elapsed);
            }
        }
        for _ in 0..12 {
            let start = Instant::now();
            let id = handle
                .call(|f| {
                    let session = f.create_session(c"bench.exe").unwrap().0.get();
                    f.drain_effects();
                    session
                })
                .unwrap();
            opens.push(start.elapsed().as_micros());
            handle
                .call(move |f| {
                    f.command(id, SessionCommand::Remove);
                    f.drain_effects();
                })
                .unwrap();
        }
        for (kind, stage) in [
            "pipe-key",
            "receive",
            "actor-queue",
            "actor-execute",
            "reply",
            "actor-cpu",
            "reply-worker-wake",
            "client-after-write",
        ]
        .into_iter()
        .zip(&mut stages)
        {
            summarize(label, kind, stage);
        }
        summarize(label, "new-session", &mut opens);
    }
    handle.call(|f| f.stop()).unwrap();
    assert!(
        native_failures.is_empty(),
        "incomplete native scenarios or transport errors: {native_failures:?}"
    );
}
