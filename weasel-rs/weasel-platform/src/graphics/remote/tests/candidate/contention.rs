//! Controlled WARP latency measurement: dedicated fixture process and two
//! logical CPUs only. No installed input method, foreground or user data.
use super::*;
use crate::graphics::{
    bridge::{RemoteDrawRequest, RemoteFrameState},
    independent::{IndependentRenderer, RendererBackend},
    local::{CandidateRequest, LocalCandidateRenderer},
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use weasel_core::{candidate::frame::make_candidate_frame, render_backend::D2dDevicePreference};
use weasel_ipc::render::wire::Lease;
use windows_sys::Win32::System::Threading::{
    ABOVE_NORMAL_PRIORITY_CLASS, GetPriorityClass, GetProcessAffinityMask, HIGH_PRIORITY_CLASS,
    NORMAL_PRIORITY_CLASS, SetPriorityClass, SetProcessAffinityMask,
};

struct Affinity(usize);
impl Affinity {
    fn limit() -> Self {
        let mut old = 0;
        let mut system = 0;
        // SAFETY: test process only; outputs are writable. Scope restores mask on drop.
        unsafe {
            assert_ne!(
                GetProcessAffinityMask(GetCurrentProcess(), &mut old, &mut system),
                0
            );
            let low = old.isolate_lowest_one();
            let rest = old & !low;
            let second = rest.isolate_lowest_one();
            assert_ne!(second, 0, "requires two available CPUs");
            assert_ne!(SetProcessAffinityMask(GetCurrentProcess(), low | second), 0);
        }
        Self(old)
    }
}
impl Drop for Affinity {
    fn drop(&mut self) {
        // SAFETY: restores only this test process's original CPU affinity.
        unsafe {
            SetProcessAffinityMask(GetCurrentProcess(), self.0);
        }
    }
}

struct Load {
    stop: Arc<AtomicBool>,
    workers: Vec<thread::JoinHandle<()>>,
}
impl Load {
    fn start() -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let workers = (0..4)
            .map(|_| {
                let stop = stop.clone();
                thread::spawn(move || {
                    let expires = Instant::now() + Duration::from_secs(20);
                    let mut value = 1u64;
                    while !stop.load(Ordering::Relaxed) && Instant::now() < expires {
                        for _ in 0..8192 {
                            value = std::hint::black_box(
                                value.wrapping_mul(6364136223846793005).wrapping_add(1),
                            );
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
        self.stop.store(true, Ordering::Release);
        for worker in self.workers.drain(..) {
            worker.join().unwrap();
        }
    }
}

fn stats(name: &str, mut times: Vec<Duration>) {
    times.sort_unstable();
    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
    println!(
        "contention {name}: n={} median={:.2} p95={:.2} max={:.2} ms",
        times.len(),
        ms(times[times.len() / 2]),
        ms(times[(times.len() * 95).div_ceil(100) - 1]),
        ms(*times.last().unwrap())
    );
}

fn wait_ready(
    window: &mut WindowGraphics,
    frame: &weasel_core::candidate::frame::CandidateFrame,
    request: impl Fn() -> RemoteDrawRequest,
) {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        match window.prepare_remote_frame(frame, request()) {
            RemoteFrameState::Ready => {
                assert!(window.remote_frame(frame, request()));
                return;
            }
            RemoteFrameState::Pending => {}
            other => panic!("unexpected WARP state {other:?}"),
        }
        let mut message = MSG::default();
        // SAFETY: drain only the test window's render completion notification.
        unsafe {
            if PeekMessageW(
                &mut message,
                request().hwnd as _,
                WM_APP + 2,
                WM_APP + 2,
                PM_REMOVE,
            ) != 0
            {
                continue;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            assert!(!remaining.is_zero(), "WARP frame timeout");
            assert_ne!(
                MsgWaitForMultipleObjectsEx(
                    0,
                    std::ptr::null(),
                    remaining.as_millis().max(1) as u32,
                    QS_POSTMESSAGE,
                    0
                ),
                windows_sys::Win32::Foundation::WAIT_FAILED
            );
        }
    }
}

#[test]
#[ignore = "isolated renderer executable; query real Windows priority"]
fn actual_renderer_priority_preferences() {
    let binary = std::path::PathBuf::from(
        std::env::var_os("WEASEL_RENDERER_TEST_EXE").expect("staged renderer"),
    )
    .canonicalize()
    .unwrap();
    let session = crate::process::session_id().unwrap();
    // SAFETY: query this test process only; no priority change to the host.
    let parent = unsafe { GetPriorityClass(GetCurrentProcess()) };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    for (i, value, expected) in [
        (1, "normal", NORMAL_PRIORITY_CLASS),
        (2, "above_normal", ABOVE_NORMAL_PRIORITY_CLASS),
        (3, "high", HIGH_PRIORITY_CLASS),
        (4, "realtime", ABOVE_NORMAL_PRIORITY_CLASS),
    ] {
        let root = tempfile::tempdir().unwrap();
        let nonce = u64::from(std::process::id()) * 100 + i;
        let endpoint = format!(
            "{}-fixture-{nonce}",
            crate::graphics::independent::endpoint_name().unwrap()
        );
        let worker = Worker(
            Command::new(&binary)
                .args(["--fixture", &nonce.to_string(), "0", value])
                .env("TEMP", root.path())
                .spawn()
                .unwrap(),
        );
        runtime.block_on(async {
            let deadline = Instant::now() + TIMEOUT;
            loop {
                if ClientOptions::new().open(&endpoint).is_ok() {
                    break;
                }
                assert!(Instant::now() < deadline);
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        });
        // SAFETY: only the isolated fixture child and this test process are queried.
        unsafe {
            assert_eq!(GetPriorityClass(worker.0.as_raw_handle()), expected);
            assert_eq!(GetPriorityClass(GetCurrentProcess()), parent);
        }
        let directory = root.path().join("rime.weasel");
        let state_dir = directory.join("rabbit-logs");
        let log = state_dir.join(format!("renderer-{session}.log"));
        let deadline = Instant::now() + TIMEOUT;
        loop {
            if std::fs::read_to_string(&log)
                .is_ok_and(|text| text.contains("logging initialized") && text.contains("pid="))
            {
                break;
            }
            assert!(Instant::now() < deadline, "real Renderer log not written");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            state_dir
                .join(format!("renderer-{session}.state"))
                .is_file()
        );
        assert!(!directory.join(format!("renderer-{session}.log")).exists());
        let status = crate::render_diagnostics::read(&directory, session)
            .unwrap()
            .unwrap();
        assert_eq!(
            status.process_priority.as_deref(),
            Some(if value == "realtime" {
                "above_normal"
            } else {
                value
            })
        );
        drop(worker);
        assert!(
            crate::render_diagnostics::read(&directory, session)
                .unwrap()
                .is_none()
        );
    }
}

#[cfg(all(feature = "renderer-supervisor", feature = "independent-renderer"))]
#[test]
#[ignore = "actual renderer lifecycle, real candidate presentation on Windows"]
fn actual_renderer_hot_enable_first_frame() {
    use crate::process::RendererProcess;
    use std::os::windows::io::FromRawHandle;
    use weasel_core::render_backend::RendererPriority;
    use windows_sys::Win32::System::{
        Pipes::GetNamedPipeServerProcessId,
        Threading::{OpenProcess, SYNCHRONIZATION_SYNCHRONIZE, WaitForSingleObject},
    };
    let _sta = crate::process::Sta::new().unwrap();
    let binary = std::path::PathBuf::from(
        std::env::var_os("WEASEL_RENDERER_TEST_EXE").expect("staged renderer"),
    )
    .canonicalize()
    .unwrap();
    let root = tempfile::tempdir().unwrap();
    let nonce = u64::from(std::process::id()) * 100 + 96;
    let endpoint = format!(
        "{}-fixture-{nonce}",
        crate::graphics::independent::endpoint_name().unwrap()
    );
    let exe = binary.clone();
    let directory = root.path().to_owned();
    let supervisor = RendererProcess::start_fixture(0, move |mode, priority| {
        let mut command = Command::new(&exe);
        command
            .args([
                "--fixture",
                &nonce.to_string(),
                &mode.to_string(),
                priority.as_config(),
            ])
            .env("TEMP", &directory);
        command
    })
    .unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let _enter = runtime.enter();
    let mut measure =
        IndependentRenderer::new_selected(RendererBackend::Direct2d(D2dDevicePreference::CpuFirst))
            .unwrap();
    let prepared = measure
        .prepare(
            &snapshot(1, 1, 96),
            Lease {
                id: Some(id(1)),
                slot: 0,
            },
        )
        .unwrap()
        .unwrap();
    let frame = prepared.frame;
    let size = frame.layout().size;
    let mut shared = new_shared_graphics();
    assert_eq!(shared.ensure(), 0);
    let only = std::env::var("WEASEL_TEST_INDEPENDENT_RENDERER").ok();
    for (mode, backend, direct) in [
        (1, "Direct2D", true),
        (10, "D2D CPU-first", false),
        (3, "DX12", true),
        (8, "Vulkan", false),
    ] {
        if only
            .as_deref()
            .is_some_and(|filter| !backend.starts_with(filter))
        {
            continue;
        }
        assert!(
            ClientOptions::new().open(&endpoint).is_err(),
            "renderer running in legacy mode"
        );
        let host = create_window(
            WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP,
            0,
            640,
            500,
        );
        let mut window = new_window_graphics();
        assert_eq!(
            window.rebuild(
                &shared,
                host.0 as isize,
                size.width as u32,
                size.height as u32,
                0
            ),
            0
        );
        window.remote.expected = Some(binary.clone());
        window.remote.endpoint = Some(endpoint.clone());
        window.remote.test_direct = direct;
        let req = || RemoteDrawRequest {
            hwnd: host.0 as isize,
            anchor: Rect {
                left: 40,
                top: 30,
                right: 42,
                bottom: 40,
            },
            work: Rect {
                left: 0,
                top: 0,
                right: 1600,
                bottom: 1000,
            },
            dpi: 96,
            mode,
            reversed: false,
            hover: -1,
            bar_scale: 1.0,
            highlighted_override: -1,
        };
        // Inject the exact race: first frame arrives before the server's hot
        // enable starts the child. No failure, fallback, or new stream allowed.
        assert_eq!(
            window.prepare_remote_frame(&frame, req()),
            RemoteFrameState::Pending
        );
        let stream = window.remote.allocation().unwrap().0;
        thread::sleep(Duration::from_millis(150));
        assert_eq!(
            window.prepare_remote_frame(&frame, req()),
            RemoteFrameState::Pending
        );
        let begin = Instant::now();
        supervisor
            .reconfigure(mode, RendererPriority::AboveNormal)
            .unwrap();
        wait_ready(&mut window, &frame, req);
        assert_eq!(
            window.remote.allocation().unwrap().0,
            stream,
            "startup discarded first stream"
        );
        if direct {
            assert!(
                window
                    .resources
                    .as_ref()
                    .unwrap()
                    .remote_content
                    .borrow()
                    .is_some(),
                "unexpected surface-to-copy fallback"
            );
        }
        println!(
            "{backend}: hot enable to remote first frame {:?}",
            begin.elapsed()
        );
        let pipe = ClientOptions::new().open(&endpoint).unwrap();
        let mut pid = 0;
        assert_ne!(
            // SAFETY: live isolated fixture pipe and writable PID output.
            unsafe { GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut pid) },
            0
        );
        // SAFETY: PID belongs to the isolated fixture; synchronize only.
        let child = unsafe { OpenProcess(SYNCHRONIZATION_SYNCHRONIZE, 0, pid) };
        assert!(!child.is_null());
        // SAFETY: successful process open transfers the handle.
        let child = unsafe { std::os::windows::io::OwnedHandle::from_raw_handle(child) };
        drop(pipe);
        supervisor
            .reconfigure(0, RendererPriority::AboveNormal)
            .unwrap();
        assert_eq!(
            // SAFETY: isolated child handle remains live through wait.
            unsafe { WaitForSingleObject(child.as_raw_handle(), 5000) },
            windows_sys::Win32::Foundation::WAIT_OBJECT_0
        );
        assert!(ClientOptions::new().open(&endpoint).is_err());
        // The existing host may never observe the intermediate Off style.
        // Keep its old connection alive and send a fresh candidate revision
        // while the previous renderer is already gone.
        let next = make_candidate_frame(
            frame.content().clone(),
            frame.status().clone(),
            frame.style().clone(),
            frame.layout().clone(),
            2,
            1.0,
            false,
        );
        supervisor
            .reconfigure(mode, RendererPriority::AboveNormal)
            .unwrap();
        wait_ready(&mut window, &next, req);
        assert_ne!(
            window.remote.allocation().unwrap().0,
            stream,
            "re-enable retained dead stream"
        );
        if direct {
            assert!(
                window
                    .resources
                    .as_ref()
                    .unwrap()
                    .remote_content
                    .borrow()
                    .is_some(),
                "restart fell back to copy"
            );
        }
        let pipe = ClientOptions::new().open(&endpoint).unwrap();
        let mut pid = 0;
        assert_ne!(
            // SAFETY: live isolated fixture pipe and writable PID output.
            unsafe { GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut pid) },
            0
        );
        // SAFETY: authenticated fixture process, synchronize only.
        let child = unsafe { OpenProcess(SYNCHRONIZATION_SYNCHRONIZE, 0, pid) };
        assert!(!child.is_null());
        // SAFETY: successful process open transfers the handle.
        let child = unsafe { std::os::windows::io::OwnedHandle::from_raw_handle(child) };
        drop(pipe);
        drop(window);
        supervisor
            .reconfigure(0, RendererPriority::AboveNormal)
            .unwrap();
        assert_eq!(
            // SAFETY: isolated child handle stays live through wait.
            unsafe { WaitForSingleObject(child.as_raw_handle(), 5000) },
            windows_sys::Win32::Foundation::WAIT_OBJECT_0
        );
        println!("{backend}: same host re-enabled without fallback");
    }
}

#[test]
#[ignore = "isolated WARP process; limited two-CPU scheduling benchmark"]
fn actual_warp_affinity_contention() {
    let _affinity = Affinity::limit();
    let _sta = crate::process::Sta::new().unwrap();
    let binary = std::path::PathBuf::from(
        std::env::var_os("WEASEL_RENDERER_TEST_EXE").expect("staged renderer"),
    )
    .canonicalize()
    .unwrap();
    let root = tempfile::tempdir().unwrap();
    let nonce = u64::from(std::process::id());
    let endpoint = format!(
        "{}-fixture-{nonce}",
        crate::graphics::independent::endpoint_name().unwrap()
    );
    let worker = Worker(
        Command::new(&binary)
            .args(["--fixture", &nonce.to_string(), "9"])
            .env("TEMP", root.path())
            .spawn()
            .unwrap(),
    );
    // SAFETY: query masks for the fixture process and its own child only.
    unsafe {
        let (mut parent, mut child, mut system) = (0, 0, 0);
        assert_ne!(
            GetProcessAffinityMask(GetCurrentProcess(), &mut parent, &mut system),
            0
        );
        assert_ne!(
            GetProcessAffinityMask(worker.0.as_raw_handle(), &mut child, &mut system),
            0
        );
        assert_eq!(
            parent, child,
            "fixture child must inherit the two-CPU limit"
        );
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            if ClientOptions::new().open(&endpoint).is_ok() {
                break;
            }
            assert!(Instant::now() < deadline);
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    });
    if std::env::var_os("WEASEL_TEST_EXPECT_ABOVE_NORMAL").is_some() {
        // SAFETY: only query the fixture child's process object.
        let priority = unsafe { GetPriorityClass(worker.0.as_raw_handle()) };
        assert_eq!(priority, ABOVE_NORMAL_PRIORITY_CLASS);
    }
    let mut measure =
        IndependentRenderer::new_selected(RendererBackend::Direct2d(D2dDevicePreference::CpuFirst))
            .unwrap();
    let prepared = measure
        .prepare(
            &snapshot(1, 1, 96),
            Lease {
                id: Some(id(1)),
                slot: 0,
            },
        )
        .unwrap()
        .unwrap();
    let frame = prepared.frame;
    let size = frame.layout().size;
    let mut shared = new_shared_graphics();
    assert_eq!(shared.ensure(), 0);
    for (name, priority, loaded) in [
        ("idle-normal", NORMAL_PRIORITY_CLASS, false),
        ("loaded-normal-a", NORMAL_PRIORITY_CLASS, true),
        ("loaded-above", ABOVE_NORMAL_PRIORITY_CLASS, true),
        ("loaded-normal-b", NORMAL_PRIORITY_CLASS, true),
    ] {
        // SAFETY: only the child process started by this isolated fixture.
        unsafe {
            assert_ne!(SetPriorityClass(worker.0.as_raw_handle(), priority), 0);
            assert_eq!(GetPriorityClass(worker.0.as_raw_handle()), priority);
        }
        let _load = loaded.then(Load::start);
        let mut cold = Vec::new();
        let mut hot = Vec::new();
        for _ in 0..6 {
            let host = create_window(
                WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP,
                0,
                640,
                500,
            );
            let mut window = new_window_graphics();
            assert_eq!(
                window.rebuild(
                    &shared,
                    host.0 as isize,
                    size.width as u32,
                    size.height as u32,
                    0
                ),
                0
            );
            window.remote.expected = Some(binary.clone());
            window.remote.endpoint = Some(endpoint.clone());
            let req = || RemoteDrawRequest {
                hwnd: host.0 as isize,
                anchor: Rect {
                    left: 40,
                    top: 30,
                    right: 42,
                    bottom: 40,
                },
                work: Rect {
                    left: 0,
                    top: 0,
                    right: 1600,
                    bottom: 1000,
                },
                dpi: 96,
                mode: 10,
                reversed: false,
                hover: -1,
                bar_scale: 1.0,
                highlighted_override: -1,
            };
            for revision in 1..=5 {
                let candidate = make_candidate_frame(
                    frame.content().clone(),
                    frame.status().clone(),
                    frame.style().clone(),
                    frame.layout().clone(),
                    revision,
                    1.0,
                    false,
                );
                let start = Instant::now();
                wait_ready(&mut window, &candidate, req);
                let elapsed = start.elapsed();
                if revision == 1 {
                    cold.push(elapsed);
                } else {
                    hot.push(elapsed);
                }
            }
        }
        stats(&format!("{name}/reopen"), cold);
        stats(&format!("{name}/warm"), hot);
    }
    // Compare the in-process WARP path using the same scene and hidden HWND.
    crate::graphics::set_vello_requested(false, "auto");
    for (name, loaded) in [("idle-local", false), ("loaded-local", true)] {
        let _load = loaded.then(Load::start);
        let host = create_window(
            WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP,
            0,
            640,
            500,
        );
        let mut local = LocalCandidateRenderer::default();
        let mut times = Vec::new();
        for revision in 0..=24 {
            let begin = Instant::now();
            let size = local
                .prepare(CandidateRequest {
                    hwnd: host.0 as isize,
                    content: frame.content().clone(),
                    status: frame.status().clone(),
                    style: frame.style().clone(),
                    dpi: 96.0,
                    work_area: Rect {
                        left: 0,
                        top: 0,
                        right: 1600,
                        bottom: 1000,
                    },
                    icon_size: 32,
                    initial_size: size,
                })
                .unwrap();
            local.resize(size).unwrap();
            local.present().unwrap();
            if revision > 0 {
                times.push(begin.elapsed());
            }
        }
        stats(name, times);
    }
}

#[test]
fn owner_geometry_preserves_actual_warp_pixels() {
    let _sta = crate::process::Sta::new().unwrap();
    let backend = RendererBackend::Direct2d(D2dDevicePreference::CpuFirst);
    let mut measured = IndependentRenderer::new_selected(backend).unwrap();
    let mut owner = IndependentRenderer::new_selected(backend).unwrap();
    for (n, (kind, dpi)) in [(1, 96), (0, 96), (2, 96), (1, 192), (0, 192), (2, 192)]
        .into_iter()
        .enumerate()
    {
        let revision = n as u64 + 1;
        let lease = Lease {
            id: Some(id(revision)),
            slot: 0,
        };
        let mut request = snapshot(revision, kind, dpi);
        // Explicitly use owner presentation for both: only the geometry source changes.
        request.owner_presentation = true;
        request.bar_scale = 1.0;
        let mut baseline = measured.prepare(&request, lease).unwrap().unwrap();
        request.host_layout = Some(crate::graphics::remote::model::encode_layout(
            baseline.frame.layout(),
        ));
        let mut owned = owner.prepare(&request, lease).unwrap().unwrap();
        assert_eq!(baseline.metadata, owned.metadata);
        let expected = measured.render_bgra(&mut baseline).unwrap();
        let actual = owner.render_bgra(&mut owned).unwrap();
        assert_eq!(
            actual, expected,
            "owner geometry changed WARP pixels: layout {kind} / {dpi} DPI"
        );
    }
}
