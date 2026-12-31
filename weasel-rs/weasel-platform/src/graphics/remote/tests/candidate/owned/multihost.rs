//! Isolated multi-process focus and memory scaling experiment. No installed TIP.
use super::*;
use std::path::PathBuf;

struct Frontend {
    worker: Worker,
    root: PathBuf,
    hwnd: HWND,
    sequence: usize,
}
impl Frontend {
    fn call(&mut self, command: &str) -> String {
        self.sequence += 1;
        let seq = self.sequence;
        publish(&self.root, &format!("command-{seq}"), command);
        read(&self.root, &format!("reply-{seq}"))
    }
    fn private(&self) -> usize {
        memory(self.worker.0.as_raw_handle()).0
    }
}
fn launch_renderer(
    exe: &Path,
    nonce: u64,
    mode: u8,
    endpoint: &str,
    root: &Path,
    simulated: bool,
) -> Worker {
    let mut command = Command::new(exe);
    command
        .args([
            "--exact",
            "graphics::remote::tests::candidate::owned::owned_fixture_child",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("WEASEL_TEST_NONCE", nonce.to_string())
        .env("WEASEL_TEST_MODE", mode.to_string())
        .env_remove("WEASEL_TEST_FOREGROUND_WINDOW")
        .env("TEMP", root);
    if simulated {
        command.env("WEASEL_TEST_FOREGROUND_FILE", root.join("foreground"));
    } else {
        command.env_remove("WEASEL_TEST_FOREGROUND_FILE");
    }
    let worker = Worker(command.spawn().unwrap());
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let end = Instant::now() + TIMEOUT;
        loop {
            if ClientOptions::new().open(endpoint).is_ok() {
                break;
            }
            assert!(Instant::now() < end, "renderer pipe startup");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    });
    worker
}
#[test]
#[ignore = "interactive multi-process test, one real renderer and eight fixture hosts"]
fn multi_host_window_ab() {
    let _sta = crate::process::Sta::new().unwrap();
    // SAFETY: isolated fixture windows use physical coordinates.
    let previous =
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    assert!(!previous.is_null());
    let _dpi = DesktopScope(previous);
    let origin = create_window(0, WS_VISIBLE, 800, 600);
    // SAFETY: activate only the isolated coordinator fixture.
    unsafe {
        ShowWindow(origin.0, SW_SHOW);
        SetForegroundWindow(origin.0);
    }
    pump();
    // SAFETY: read-only foreground query; origin is the fixture's window.
    let simulated = unsafe { GetForegroundWindow() != origin.0 };
    if simulated {
        assert_eq!(
            std::env::var("WEASEL_MULTI_ALLOW_LOCKED").as_deref(),
            Ok("1"),
            "interactive desktop unavailable"
        );
        println!(
            "MULTI locked desktop: simulated foreground identities; real processes/IPC/devices but no Windows foreground event claim"
        );
    }
    let mode = std::env::var("WEASEL_MULTI_MODE").expect("legacy, split, owned");
    let backend = std::env::var("WEASEL_MULTI_BACKEND").unwrap_or_else(|_| "cpu".into());
    let native = match backend.as_str() {
        "cpu" => 10,
        "gpu" => 5,
        "dx12" => 7,
        "vulkan" => 8,
        _ => panic!("backend"),
    };
    let actual = if mode == "owned" { native + 16 } else { native };
    let exe = std::env::current_exe().unwrap().canonicalize().unwrap();
    let nonce = u64::from(std::process::id()) * 100 + 89;
    let endpoint = format!(
        "{}-fixture-{nonce}",
        crate::graphics::independent::endpoint_name().unwrap()
    );
    let temp = tempfile::tempdir().unwrap();
    if simulated {
        publish(temp.path(), "foreground", &(origin.0 as usize).to_string());
    }
    let mut renderer = (mode != "legacy")
        .then(|| launch_renderer(&exe, nonce, actual, &endpoint, temp.path(), simulated));
    let mut fronts = Vec::new();
    let mut baseline = Vec::new();
    for i in 0..8 {
        let root = temp.path().join(i.to_string());
        fs::create_dir(&root).unwrap();
        let mut command = Command::new(&exe);
        command
            .args([
                "--exact",
                "graphics::remote::tests::candidate::owned::multihost::multi_host_child",
                "--ignored",
                "--nocapture",
                "--test-threads=1",
            ])
            .env("WEASEL_MULTI_DIR", &root)
            .env("WEASEL_MULTI_MODE", &mode)
            .env("WEASEL_MULTI_BACKEND", &backend)
            .env("WEASEL_MULTI_ENDPOINT", &endpoint);
        if simulated {
            command.env(
                "WEASEL_TEST_FOREGROUND_FILE",
                temp.path().join("foreground"),
            );
        } else {
            command.env_remove("WEASEL_TEST_FOREGROUND_FILE");
        }
        let worker = Worker(command.spawn().unwrap());
        let hwnd = read(&root, "ready").parse::<usize>().unwrap() as HWND;
        assert!(!hwnd.is_null());
        let front = Frontend {
            worker,
            root,
            hwnd,
            sequence: 0,
        };
        baseline.push(front.private());
        fronts.push(front);
    }
    thread::sleep(Duration::from_millis(1000));
    let renderer_baseline = renderer
        .as_ref()
        .map_or(0, |r| memory(r.0.as_raw_handle()).0);
    let mut visible: HWND = std::ptr::null_mut();
    let mut current: Option<usize> = None;
    let mut switches = Vec::new();
    let repeat = std::env::var("WEASEL_MULTI_SWITCHES")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(24)
        .clamp(8, 512);
    for i in (0..8).chain((0..8).cycle().take(repeat)) {
        if let Some(old) = current {
            if old != i {
                // Current foreground fixture can activate the next fixture.
                let target = fronts[i].hwnd as usize;
                if simulated {
                    publish(temp.path(), "foreground", &target.to_string());
                } else {
                    assert_eq!(fronts[old].call(&format!("focus {target}")), "ok");
                }
                if mode == "owned" {
                    let pid = renderer.as_ref().unwrap().0.id();
                    if !simulated {
                        wait(
                            || owned_visible(pid).is_null(),
                            "actual cross-process focus hides prior candidate",
                        );
                    }
                    assert_eq!(fronts[old].call("stale"), "ok");
                    assert!(
                        owned_visible(pid).is_null(),
                        "background client resurrected a window"
                    );
                }
                assert_eq!(fronts[old].call("hide"), "ok");
            }
        } else {
            // SAFETY: coordinator owns current foreground; target is a known live test HWND.
            if simulated {
                publish(
                    temp.path(),
                    "foreground",
                    &(fronts[i].hwnd as usize).to_string(),
                );
            } else {
                // SAFETY: activate only the live window of a test-owned child process.
                unsafe {
                    SetForegroundWindow(fronts[i].hwnd);
                }
            }
        }
        let target = fronts[i].hwnd;
        if !simulated {
            wait(
                // SAFETY: compare the returned foreground identity to the live fixture HWND.
                || unsafe { GetForegroundWindow() == target },
                "activate real host",
            );
        }
        let time = fronts[i].call("show").parse::<f64>().unwrap();
        switches.push(time);
        if mode == "owned" {
            let hwnd = owned_visible(renderer.as_ref().unwrap().0.id());
            assert!(!hwnd.is_null());
            if !visible.is_null() {
                assert_eq!(visible, hwnd, "renderer HWND was recreated on host switch");
            }
            visible = hwnd;
            if !simulated {
                assert_eq!(
                    // SAFETY: read-only foreground window query.
                    unsafe { GetForegroundWindow() },
                    target,
                    "candidate stole foreground focus"
                );
            }
        }
        current = Some(i);
        if switches.len() <= 8 && [1, 2, 4, 8].contains(&switches.len()) {
            let n = switches.len();
            let clients = fronts[..n].iter().map(Frontend::private).sum::<usize>();
            let delta = clients.saturating_sub(baseline[..n].iter().sum());
            let worker = renderer
                .as_ref()
                .map_or(0, |r| memory(r.0.as_raw_handle()).0);
            println!(
                "MULTI mode={mode} backend={backend} hosts={n} front={clients} front_delta={delta} renderer={worker} renderer_idle={renderer_baseline} total={}",
                clients + worker
            );
        }
    }
    let clients = fronts.iter().map(Frontend::private).sum::<usize>();
    let worker_bytes = renderer
        .as_ref()
        .map_or(0, |r| memory(r.0.as_raw_handle()).0);
    println!(
        "MULTI mode={mode} backend={backend} final_front={clients} final_renderer={worker_bytes} final_total={}",
        clients + worker_bytes
    );
    let mut times = switches[8..].to_vec();
    times.sort_by(f64::total_cmp);
    println!(
        "MULTI mode={mode} backend={backend} switches={} median_ms={:.3} p95_ms={:.3}",
        times.len(),
        times[times.len() / 2],
        times[times.len() * 95 / 100]
    );
    if mode == "owned" {
        // Terminate only the dedicated fixture renderer. Keep the active client
        // and let the actual authenticated reconnect path recover.
        drop(renderer.take());
        renderer = Some(launch_renderer(
            &exe,
            nonce,
            actual,
            &endpoint,
            temp.path(),
            simulated,
        ));
        thread::sleep(Duration::from_millis(500));
        assert_eq!(fronts[current.unwrap()].call("recover"), "ok");
        assert!(!owned_visible(renderer.as_ref().unwrap().0.id()).is_null());
        println!("MULTI renderer crash/reconnect passed");
    }
    if let Some(i) = current {
        assert_eq!(fronts[i].call("hide"), "ok");
    }
    for f in &mut fronts {
        assert_eq!(f.call("stop"), "ok");
        assert!(f.worker.0.wait().unwrap().success());
    }
    if let Some(ref worker) = renderer {
        thread::sleep(Duration::from_secs(1));
        assert!(owned_visible(worker.0.id()).is_null());
        println!(
            "MULTI mode={mode} backend={backend} all_hosts_closed_renderer={}",
            memory(worker.0.as_raw_handle()).0
        );
    }
}
#[test]
#[ignore = "isolated multi-host child process"]
fn multi_host_child() {
    let _sta = crate::process::Sta::new().unwrap();
    // SAFETY: apply DPI context to this fixture thread and restore with DesktopScope.
    let previous =
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    assert!(!previous.is_null());
    let _dpi = DesktopScope(previous);
    let root = PathBuf::from(std::env::var_os("WEASEL_MULTI_DIR").unwrap());
    let mode = std::env::var("WEASEL_MULTI_MODE").unwrap();
    let backend = std::env::var("WEASEL_MULTI_BACKEND").unwrap();
    let native = match backend.as_str() {
        "cpu" => 10,
        "gpu" => 5,
        "dx12" => 7,
        "vulkan" => 8,
        _ => panic!("backend"),
    };
    let endpoint = std::env::var("WEASEL_MULTI_ENDPOINT").unwrap();
    let exe = std::env::current_exe().unwrap().canonicalize().unwrap();
    let front = create_window(0, 0, 800, 600);
    // SAFETY: show test window without changing current foreground; focus is
    // assigned by another fixture during the explicit switch command.
    unsafe {
        ShowWindow(front.0, SW_SHOWNOACTIVATE);
    }
    let panel = panel::new_panel_host();
    assert!(panel.create_with_handler(0, false, std::rc::Rc::new(|_, _, _, _| {})));
    let anchor = Rect {
        left: 100,
        top: 100,
        right: 102,
        bottom: 125,
    };
    let monitor = crate::panel::monitor_area(anchor);
    assert!(monitor.valid);
    let work = monitor.work;
    let dpi = crate::panel::window_dpi(front.0 as isize).y as u32;
    let mut local = LocalCandidateRenderer::default();
    let mut external = Presenter::fixture(exe.clone(), endpoint.clone(), 0);
    let mut revision = 0;
    let mut step = 0;
    publish(&root, "ready", &(front.0 as usize).to_string());
    loop {
        step += 1;
        let cmd = read(&root, &format!("command-{step}"));
        let mut args = cmd.split_whitespace();
        let op = args.next().unwrap();
        let reply = match op {
            "focus" => {
                let hwnd = args.next().unwrap().parse::<usize>().unwrap() as HWND;
                // SAFETY: target is supplied by the parent from a live test child.
                unsafe {
                    SetForegroundWindow(hwnd);
                }
                "ok".into()
            }
            "hide" => {
                external.hide();
                local.hide_remote();
                panel.show(SW_HIDE);
                "ok".into()
            }
            "show" | "recover" | "stale" => {
                // A foreground STATIC fixture is not itself a text input control.
                // Give it explicit keyboard focus before simulating input. This also
                // waits for focus to settle after the other process activates it.
                // SAFETY: read-only query of the foreground HWND.
                let foreground = unsafe { GetForegroundWindow() };
                if op != "stale" && foreground == front.0 {
                    // SAFETY: this is the fixture's own foreground window and thread.
                    unsafe {
                        windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus(front.0);
                    }
                    pump();
                    wait(
                        || {
                            let mut info = GUITHREADINFO {
                                cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
                                ..Default::default()
                            };
                            // SAFETY: read-only query, correctly initialized output.
                            unsafe {
                                GetGUIThreadInfo(0, &mut info) != 0 && info.hwndFocus == front.0
                            }
                        },
                        "fixture keyboard focus",
                    );
                }
                revision += 1;
                let mut s = snapshot(revision, 1, dpi);
                s.content.as_mut().unwrap().highlighted = (revision % 3) as i32;
                let (content, status, style) = crate::graphics::remote::model::model(&s).unwrap();
                let now = Instant::now();
                if mode == "owned" {
                    let req = || ExternalDrawRequest {
                        hwnd: panel.hwnd(),
                        anchor,
                        work,
                        dpi,
                        mode: native + 16,
                    };
                    if op == "recover" {
                        wait(
                            || {
                                external.submit(&content, &status, &style, req())
                                    && external.shown().is_some_and(|s| s.visible)
                            },
                            "reconnect renderer",
                        );
                    } else {
                        assert!(external.submit(&content, &status, &style, req()));
                        let id = external.latest_id();
                        wait(
                            || {
                                external
                                    .shown()
                                    .is_some_and(|s| s.id == id && s.visible == (op != "stale"))
                            },
                            "window-state revision and foreground match",
                        );
                    }
                } else {
                    assert_eq!(op, "show");
                    if mode == "split" {
                        local.configure_fixture_remote(
                            exe.clone(),
                            endpoint.clone(),
                            backend == "gpu" || backend == "dx12",
                        );
                    }
                    let size = local
                        .prepare(CandidateRequest {
                            hwnd: panel.hwnd(),
                            content,
                            status,
                            style,
                            dpi: dpi as f32,
                            work_area: work,
                            icon_size: crate::panel::icon_size(),
                            initial_size: Extent {
                                width: 10,
                                height: 10,
                            },
                        })
                        .unwrap();
                    let pos = local
                        .position(&PanelPositionInput {
                            caret: anchor,
                            work_area: work,
                            window: size,
                            dpi_scale: dpi as f32 / 96.0,
                            adjust: true,
                            sticky: false,
                            reversed: false,
                        })
                        .unwrap();
                    assert!(panel.resize(size.width, size.height));
                    assert!(panel.place(pos.origin.x, pos.origin.y, false));
                    local.resize(size).unwrap();
                    if mode == "legacy" {
                        local.present_reversed(pos.reversed).unwrap();
                    } else {
                        let req = RemoteDrawRequest {
                            hwnd: panel.hwnd(),
                            anchor,
                            work,
                            dpi,
                            mode: native,
                            reversed: pos.reversed,
                            hover: -1,
                            bar_scale: 1.0,
                            highlighted_override: -1,
                        };
                        wait(
                            || local.prepare_remote(req) == RemoteFrameState::Ready,
                            "split frame",
                        );
                        assert!(local.present_remote(req));
                    }
                    panel.show(SW_SHOWNA);
                }
                if op == "show" {
                    format!("{:.3}", now.elapsed().as_secs_f64() * 1e3)
                } else {
                    "ok".into()
                }
            }
            "stop" => {
                publish(&root, &format!("reply-{step}"), "ok");
                break;
            }
            _ => panic!("unknown fixture command"),
        };
        publish(&root, &format!("reply-{step}"), &reply);
    }
}
