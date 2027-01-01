//! Real foreground fixture for the three presentation paths; no installed TIP
//! or user configuration is touched. Each benchmark invocation is a new process.
use super::*;
use crate::{
    graphics::{
        bridge::{ExternalDrawRequest, RemoteDrawRequest, RemoteFrameState},
        local::{CandidateRequest, LocalCandidateRenderer},
        remote::client::external::Presenter,
    },
    panel,
};
use weasel_core::{
    candidate::{frame::CandidateAction, layout::Extent, position::PanelPositionInput},
    render_backend::D2dDevicePreference,
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, RECT},
    System::{
        ProcessStatus::{
            K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
        },
        Threading::GetCurrentProcess,
    },
};
fn memory(handle: windows_sys::Win32::Foundation::HANDLE) -> (usize, usize) {
    let mut c = PROCESS_MEMORY_COUNTERS_EX {
        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ..Default::default()
    };
    assert_ne!(
        // SAFETY: live process handle and correctly sized out-structure.
        unsafe {
            K32GetProcessMemoryInfo(
                handle,
                (&mut c as *mut PROCESS_MEMORY_COUNTERS_EX).cast::<PROCESS_MEMORY_COUNTERS>(),
                c.cb,
            )
        },
        0
    );
    (c.PrivateUsage, c.WorkingSetSize)
}
fn rect(hwnd: HWND) -> RECT {
    let mut rect = RECT::default();
    // SAFETY: OS validates HWND; rect is a writable stack output.
    assert_ne!(unsafe { GetWindowRect(hwnd, &mut rect) }, 0);
    rect
}
struct Search {
    pid: u32,
    hwnd: HWND,
}
unsafe extern "system" fn enumerate(hwnd: HWND, param: LPARAM) -> i32 {
    // SAFETY: EnumWindows is synchronous and param points to this call's live Search.
    let found = unsafe { &mut *(param as *mut Search) };
    let mut pid = 0;
    let mut class = [0u16; 64];
    // SAFETY: HWND is supplied by EnumWindows, and outputs live through the synchronous calls.
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == found.pid && IsWindowVisible(hwnd) != 0 {
            let n = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
            if n > 0 && String::from_utf16_lossy(&class[..n as usize]) == "WeaselPanel" {
                found.hwnd = hwnd;
                return 0;
            }
        }
    }
    1
}
fn owned_visible(pid: u32) -> HWND {
    let mut result = Search {
        pid,
        hwnd: std::ptr::null_mut(),
    };
    // SAFETY: result outlives the synchronous enumeration.
    unsafe {
        EnumWindows(Some(enumerate), (&mut result as *mut Search) as LPARAM);
    }
    result.hwnd
}
fn wait(mut f: impl FnMut() -> bool, what: &str) {
    let end = Instant::now() + Duration::from_secs(15);
    while !f() {
        assert!(Instant::now() < end, "timeout: {what}");
        pump();
        thread::sleep(Duration::from_micros(250));
    }
}
fn capture_pixels(hwnd: HWND) -> (i32, i32, Vec<u8>) {
    use windows_sys::Win32::Graphics::Gdi::*;
    struct Screen(HDC);
    impl Drop for Screen {
        fn drop(&mut self) {
            // SAFETY: paired with GetDC(NULL) on this thread.
            unsafe {
                ReleaseDC(std::ptr::null_mut(), self.0);
            }
        }
    }
    struct Memory(HDC);
    impl Drop for Memory {
        fn drop(&mut self) {
            // SAFETY: owns a compatible memory DC.
            unsafe {
                DeleteDC(self.0);
            }
        }
    }
    struct Bitmap(HBITMAP);
    impl Drop for Bitmap {
        fn drop(&mut self) {
            // SAFETY: the selection guard restored the previous bitmap.
            unsafe {
                DeleteObject(self.0);
            }
        }
    }
    struct Selection(HDC, HGDIOBJ);
    impl Drop for Selection {
        fn drop(&mut self) {
            // SAFETY: both the DC and prior selection remain live.
            unsafe {
                SelectObject(self.0, self.1);
            }
        }
    }
    let r = rect(hwnd);
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    assert!(w > 0 && h > 0 && w < 8192 && h < 8192);
    // SAFETY: only capture the fixture candidate region. RAII restores the
    // selected bitmap before releasing the owned GDI objects.
    let pixels = unsafe {
        let screen = Screen(GetDC(std::ptr::null_mut()));
        assert!(!screen.0.is_null());
        let memory = Memory(CreateCompatibleDC(screen.0));
        assert!(!memory.0.is_null());
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = w;
        info.bmiHeader.biHeight = -h;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB;
        let mut bits = std::ptr::null_mut();
        let bitmap = Bitmap(CreateDIBSection(
            screen.0,
            &info,
            DIB_RGB_COLORS,
            &mut bits,
            std::ptr::null_mut(),
            0,
        ));
        assert!(!bitmap.0.is_null() && !bits.is_null());
        let prior = SelectObject(memory.0, bitmap.0);
        assert!(!prior.is_null() && prior as isize != -1);
        let _selection = Selection(memory.0, prior);
        assert_ne!(
            BitBlt(
                memory.0,
                0,
                0,
                w,
                h,
                screen.0,
                r.left,
                r.top,
                SRCCOPY | CAPTUREBLT
            ),
            0
        );
        assert_ne!(GdiFlush(), 0);
        std::slice::from_raw_parts(bits.cast::<u8>(), (w * h * 4) as usize)
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2]])
            .collect::<Vec<_>>()
    };
    (w, h, pixels)
}
fn marker(hwnd: HWND) -> (usize, i32) {
    let (w, _, pixels) = capture_pixels(hwnd);
    let mut count = 0;
    let mut left = i32::MAX;
    for (i, p) in pixels.as_chunks::<3>().0.iter().enumerate() {
        if p[0] > 180 && p[1] < 80 && p[2] < 80 {
            count += 1;
            left = left.min(i as i32 % w);
        }
    }
    (count, left)
}
fn pixels(hwnd: HWND, mode: &str, backend: &str) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let (w, h, pixels) = capture_pixels(hwnd);
    let mut hash = DefaultHasher::new();
    pixels.hash(&mut hash);
    let green = pixels
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|p| p[1] > 180 && p[0] < 140 && p[2] < 140)
        .count();
    let dark = pixels
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|p| p.iter().all(|v| *v < 80))
        .count();
    println!("WINDOW_AB captured {w}x{h}, green={green}, dark={dark}");
    assert!(
        green > 20 && dark > 20,
        "candidate text/highlight not present in capture"
    );
    if let Some(dir) = std::env::var_os("WEASEL_WINDOW_BENCH_CAPTURE_DIR") {
        let file = std::path::PathBuf::from(dir).join(format!("{mode}-{backend}-{w}x{h}.bgr"));
        std::fs::write(file, &pixels).unwrap();
    }
    hash.finish()
}

fn snapshot(n: u64, layout: i32, dpi: u32) -> RenderSnapshot {
    let mut s = super::snapshot(n, layout, dpi);
    let style = s.style.as_mut().unwrap();
    style.hilited_mark_color = 0xffff0000;
    style.inline_preedit = true;
    style.reserve_mark_space = true;
    s
}
#[test]
#[ignore = "interactive isolated HWND benchmark; run once per WEASEL_WINDOW_BENCH_MODE"]
fn renderer_window_ab() {
    let _sta = crate::process::Sta::new().unwrap();
    // SAFETY: both fixture windows and synthetic mouse coordinates use physical pixels.
    let previous =
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    assert!(!previous.is_null());
    let _dpi = DesktopScope(previous);
    let mode = std::env::var("WEASEL_WINDOW_BENCH_MODE").expect("legacy, split or owned");
    let backend = std::env::var("WEASEL_WINDOW_BENCH_BACKEND").unwrap_or_else(|_| "cpu".into());
    let gpu_first = backend != "cpu";
    let pref = if gpu_first {
        D2dDevicePreference::GpuFirst
    } else {
        D2dDevicePreference::CpuFirst
    };
    let native_mode = match backend.as_str() {
        "cpu" => 10,
        "gpu" => 5,
        "dx12" => 7,
        "vulkan" => 8,
        _ => panic!("cpu, gpu, dx12 or vulkan"),
    };
    let owned_mode = native_mode + 16;
    let no_activate = std::env::var_os("WEASEL_WINDOW_BENCH_NO_ACTIVATE").is_some();
    let foreground = if no_activate {
        create_window(WS_EX_NOACTIVATE, 0, 800, 600)
    } else {
        create_window(0, WS_VISIBLE, 800, 600)
    };
    if !no_activate {
        // SAFETY: this visible window is an isolated test fixture, not a user application.
        unsafe {
            ShowWindow(foreground.0, SW_SHOW);
            SetForegroundWindow(foreground.0);
        }
    }
    pump();
    // SAFETY: read-only foreground window query; no raw handle dereference.
    let interactive = !no_activate && unsafe { GetForegroundWindow() == foreground.0 };
    let screen_probe = std::env::var_os("WEASEL_WINDOW_BENCH_SCREEN_PROBE").is_some();
    // SAFETY: read-only foreground window query.
    let desktop_has_foreground = !unsafe { GetForegroundWindow() }.is_null();
    let can_capture = interactive || (screen_probe && desktop_has_foreground);
    if !interactive {
        println!(
            "WINDOW_AB no fixture foreground activation: simulated foreground identity; capture={can_capture}"
        );
    }
    if can_capture && !interactive {
        assert_ne!(
            // SAFETY: keep the isolated background visible without stealing focus
            // from the user's application. Only the candidate rectangle is sampled.
            unsafe {
                SetWindowPos(
                    foreground.0,
                    HWND_TOPMOST,
                    40,
                    40,
                    800,
                    600,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                )
            },
            0
        );
        pump();
    }
    if screen_probe {
        assert!(can_capture, "screen probe requires an unlocked desktop");
    }
    let monitor = panel::monitor_area(Rect {
        left: 100,
        top: 100,
        right: 102,
        bottom: 125,
    });
    let anchor = Rect {
        left: 100,
        top: 100,
        right: 102,
        bottom: 125,
    };
    let work = monitor.work;
    assert!(monitor.valid);
    let dpi = panel::window_dpi(foreground.0 as isize).y as u32;
    let client = panel::new_panel_host();
    assert!(client.create_with_handler(0, false, std::rc::Rc::new(|_, _, _, _| {})));
    let exe = std::env::current_exe().unwrap().canonicalize().unwrap();
    let nonce = u64::from(std::process::id()) * 100 + 83;
    let endpoint = format!(
        "{}-fixture-{nonce}",
        crate::graphics::independent::endpoint_name().unwrap()
    );
    let temp = tempfile::tempdir().unwrap();
    let worker = if mode == "legacy" {
        None
    } else {
        let mut command = Command::new(&exe);
        command
            .args([
                "--exact",
                "graphics::remote::tests::candidate::owned::owned_fixture_child",
                "--ignored",
                "--nocapture",
                "--test-threads=1",
            ])
            .env("WEASEL_TEST_NONCE", nonce.to_string())
            .env(
                "WEASEL_TEST_MODE",
                if mode == "owned" {
                    owned_mode
                } else {
                    native_mode
                }
                .to_string(),
            )
            .env("TEMP", temp.path());
        if interactive {
            command.env_remove("WEASEL_TEST_FOREGROUND_WINDOW");
        } else {
            command.env(
                "WEASEL_TEST_FOREGROUND_WINDOW",
                (foreground.0 as usize).to_string(),
            );
        }
        let w = Worker(command.spawn().unwrap());
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let end = Instant::now() + TIMEOUT;
            loop {
                if ClientOptions::new().open(&endpoint).is_ok() {
                    break;
                }
                assert!(Instant::now() < end);
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        });
        Some(w)
    };
    let get_mem = || {
        // SAFETY: current process pseudo-handle is always live.
        let a = memory(unsafe { GetCurrentProcess() });
        let b = worker
            .as_ref()
            .map_or((0, 0), |w| memory(w.0.as_raw_handle()));
        (a, b)
    };
    let idle_ms = std::env::var("WEASEL_WINDOW_BENCH_IDLE_MS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    thread::sleep(Duration::from_millis(idle_ms));
    let before = get_mem();
    let mut local = LocalCandidateRenderer::default();
    if mode == "split" {
        local.configure_fixture_remote(
            exe.clone(),
            endpoint.clone(),
            gpu_first && backend != "vulkan",
        );
    }
    let mut external = Presenter::fixture(
        exe.clone(),
        endpoint.clone(),
        if interactive {
            0
        } else {
            foreground.0 as usize as u64
        },
    );
    let mut latencies = Vec::new();
    // All paths use exactly the same candidate content, DPI, anchor, colors and layout.
    for i in 0..81 {
        let mut s = snapshot(i + 1, 1, dpi);
        s.content.as_mut().unwrap().highlighted = if i == 80 { 0 } else { i as i32 % 3 };
        let (content, status, style) = crate::graphics::remote::model::model(&s).unwrap();
        let now = Instant::now();
        if mode == "owned" {
            assert!(external.submit(
                &content,
                &status,
                &style,
                ExternalDrawRequest {
                    hwnd: client.hwnd(),
                    anchor,
                    work,
                    dpi,
                    mode: owned_mode
                }
            ));
            let id = external.latest_id();
            wait(
                || external.shown().is_some_and(|s| s.visible && s.id == id),
                "renderer-window present",
            );
        } else {
            let size = local
                .prepare(CandidateRequest {
                    hwnd: client.hwnd(),
                    content,
                    status,
                    style,
                    dpi: dpi as f32,
                    work_area: work,
                    icon_size: panel::icon_size(),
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
            assert!(client.resize(size.width, size.height));
            assert!(client.place(pos.origin.x, pos.origin.y, false));
            local.resize(size).unwrap();
            if mode == "legacy" {
                local.present_reversed(pos.reversed).unwrap();
            } else {
                let req = RemoteDrawRequest {
                    hwnd: client.hwnd(),
                    anchor,
                    work,
                    dpi,
                    mode: native_mode,
                    reversed: pos.reversed,
                    hover: -1,
                    bar_scale: 1.0,
                    highlighted_override: -1,
                };
                wait(
                    || local.prepare_remote(req) == RemoteFrameState::Ready,
                    "split frame ready",
                );
                assert!(local.present_remote(req));
            }
            client.show(SW_SHOWNA);
        }
        latencies.push(now.elapsed().as_secs_f64() * 1e3);
        if mode == "owned" && i == 0 {
            // The renderer has made this first frame visible, but the TIP
            // may not yet have processed the asynchronous presentation ACK.
            // Replay the two physical-pixel QQ refinement observed in ETW.
            let hwnd = owned_visible(worker.as_ref().unwrap().0.id());
            assert!(!hwnd.is_null());
            let first = rect(hwnd);
            let s = snapshot(1, 1, dpi);
            let (content, status, style) = crate::graphics::remote::model::model(&s).unwrap();
            let shifted = Rect {
                left: anchor.left - 2,
                right: anchor.right - 2,
                ..anchor
            };
            let refined = Rect {
                bottom: anchor.bottom - 2,
                ..anchor
            };
            let moved = Rect {
                left: anchor.left + 20,
                right: anchor.right + 20,
                ..anchor
            };
            let mut actual = Vec::new();
            for next in [shifted, refined, moved, anchor] {
                assert!(external.submit(
                    &content,
                    &status,
                    &style,
                    ExternalDrawRequest {
                        hwnd: client.hwnd(),
                        anchor: next,
                        work,
                        dpi,
                        mode: owned_mode
                    }
                ));
                let id = external.latest_id();
                wait(
                    || external.shown().is_some_and(|s| s.visible && s.id == id),
                    "first-frame caret refinement",
                );
                let placed = rect(hwnd);
                actual.push((placed.left, placed.top));
            }
            println!(
                "WINDOW_AB first frame {:?} refinements {actual:?}",
                (first.left, first.top)
            );
            assert_eq!(
                actual[0],
                (first.left, first.top),
                "horizontal caret refinement moved the visible window"
            );
            assert_eq!(
                actual[1],
                (first.left, first.top),
                "vertical caret refinement moved the visible window"
            );
            assert_eq!(
                actual[2],
                (first.left + 20, first.top),
                "genuine caret move was skipped"
            );
            assert_eq!(
                actual[3],
                (first.left, first.top),
                "return to original caret failed"
            );
        }
    }
    thread::sleep(Duration::from_millis(150));
    pump();
    let after = get_mem();
    let visible = if mode == "owned" {
        owned_visible(worker.as_ref().unwrap().0.id())
    } else {
        client.hwnd() as HWND
    };
    assert!(!visible.is_null());
    let r = rect(visible);
    if mode == "owned" && std::env::var_os("WEASEL_WINDOW_BENCH_POPUP").is_some() {
        popup::verify(foreground.0, visible);
    }
    let hash = if can_capture {
        format!("{:016x}", pixels(visible, &mode, &backend))
    } else {
        "not-sampled".into()
    };
    let mut steady = latencies[1..].to_vec();
    steady.sort_by(f64::total_cmp);
    println!(
        "WINDOW_AB mode={mode} backend={backend} dpi={dpi} idle_ms={idle_ms} cold_ms={:.3} median_ms={:.3} p95_ms={:.3} p99_ms={:.3} max_ms={:.3} before={before:?} after={after:?} rect={},{},{},{} pixels={hash}",
        latencies[0],
        steady[steady.len() / 2],
        steady[steady.len() * 95 / 100],
        steady[steady.len() * 99 / 100],
        steady[steady.len() - 1],
        r.left,
        r.top,
        r.right,
        r.bottom
    );
    if mode == "owned" {
        if backend == "vulkan" {
            // Verify the real selected HWND style rather than trusting a status
            // label; fallback must retain NOREDIRECTIONBITMAP.
            // SAFETY: this is the fixture's live candidate HWND; read its style only.
            let style = unsafe { GetWindowLongPtrW(visible, GWL_EXSTYLE) } as u32;
            if std::env::var_os("WEASEL_RENDER_TEST_VULKAN_NATIVE").is_some() {
                assert_eq!(style & WS_EX_NOREDIRECTIONBITMAP, 0);
            }
            if std::env::var_os("WEASEL_RENDER_TEST_DISABLE_VULKAN_NATIVE").is_some() {
                assert_ne!(style & WS_EX_NOREDIRECTIONBITMAP, 0);
            }
        }
        // Change the actual extent and restore it, exercising swapchain
        // reconfiguration without replacing the visible HWND.
        for enlarged in [true, false] {
            let mut s = snapshot(100, 1, dpi);
            if enlarged {
                s.content.as_mut().unwrap().candidates[0] = super::text("候选窗口重新调整大小测试");
            }
            let (content, status, style) = crate::graphics::remote::model::model(&s).unwrap();
            assert!(external.submit(
                &content,
                &status,
                &style,
                ExternalDrawRequest {
                    hwnd: client.hwnd(),
                    anchor,
                    work,
                    dpi,
                    mode: owned_mode
                }
            ));
            let id = external.latest_id();
            wait(
                || external.shown().is_some_and(|s| s.visible && s.id == id),
                "resize present",
            );
            assert_eq!(
                owned_visible(worker.as_ref().unwrap().0.id()),
                visible,
                "resize recreated HWND"
            );
            let new = rect(visible);
            if enlarged {
                assert_ne!(
                    (new.right - new.left, new.bottom - new.top),
                    (r.right - r.left, r.bottom - r.top)
                );
            } else {
                assert_eq!(
                    (new.left, new.top, new.right, new.bottom),
                    (r.left, r.top, r.right, r.bottom)
                );
            }
        }
        if backend == "vulkan" && std::env::var_os("WEASEL_RENDER_TEST_VULKAN_NATIVE").is_some() {
            assert_ne!(
                // SAFETY: this message targets only the fixture's live native HWND;
                // it exercises DWM reapplication without changing system settings.
                unsafe { PostMessageW(visible, WM_DWMCOMPOSITIONCHANGED, 0, 0) },
                0
            );
        }
        if can_capture {
            thread::sleep(Duration::from_millis(150));
            assert_eq!(
                format!("{:016x}", pixels(visible, &mode, &backend)),
                hash,
                "resize roundtrip altered pixels"
            );
        }
        // The TSF-side benchmark never initializes local graphics until after memory sampling.
        let s = snapshot(1, 1, dpi);
        let (content, status, style) = crate::graphics::remote::model::model(&s).unwrap();
        let size = local
            .prepare_standalone(
                CandidateRequest {
                    hwnd: client.hwnd(),
                    content,
                    status,
                    style,
                    dpi: dpi as f32,
                    work_area: work,
                    icon_size: panel::icon_size(),
                    initial_size: Extent {
                        width: 10,
                        height: 10,
                    },
                },
                pref,
            )
            .unwrap();
        assert_eq!(
            (r.right - r.left, r.bottom - r.top),
            (size.width, size.height)
        );
        let frame = local.frame().unwrap();
        let hit = frame.presentation(false).hits[1];
        let x = (hit.left + hit.right) / 2;
        let y = (hit.top + hit.bottom) / 2;
        let lp = ((y as u32) << 16 | (x as u32 & 0xffff)) as isize;
        // SAFETY: value-only mouse messages to the isolated renderer fixture's own HWND.
        unsafe {
            assert_ne!(PostMessageW(visible, WM_LBUTTONDOWN, 1, lp), 0);
        }
        wait(
            || {
                let action = external.take_action();
                if action.action == CandidateAction::None {
                    return false;
                }
                assert_eq!(
                    (action.action, action.index),
                    (CandidateAction::Highlight, 1)
                );
                true
            },
            "mouse-down highlights an unhighlighted candidate",
        );
        let old_id = external.latest_id().unwrap();
        let (mut highlighted, status, style) = crate::graphics::remote::model::model(&s).unwrap();
        highlighted.highlighted = 1;
        // librime GetPreedit derives the segmented preedit from the highlighted
        // candidate, so a real reply need not be byte-identical here.
        highlighted.preedit.text = "shu ru'fa".encode_utf16().collect();
        assert!(external.submit(
            &highlighted,
            &status,
            &style,
            ExternalDrawRequest {
                hwnd: client.hwnd(),
                anchor,
                work,
                dpi,
                mode: owned_mode
            }
        ));
        let new_id = external.latest_id().unwrap();
        assert!(new_id.revision > old_id.revision);
        assert_eq!(new_id.input_revision, old_id.input_revision);
        if can_capture {
            wait(
                || {
                    external
                        .shown()
                        .is_some_and(|s| s.id == Some(new_id) && s.visible)
                },
                "highlight/preedit acknowledgement presented",
            );
            // The actual composited blue marker must be at the second candidate
            // and smaller while the button remains held, not just the model.
            thread::sleep(Duration::from_millis(50));
            let pressed = marker(visible);
            assert!(pressed.0 > 0, "pressed marker missing");
            assert!(
                pressed.1 >= hit.left - 2 && pressed.1 <= hit.right,
                "marker did not move to second candidate: {pressed:?} hit {hit:?}"
            );
            // Release outside: no commit, full marker back on candidate two.
            // SAFETY: value-only message to the live fixture HWND.
            assert_ne!(unsafe { PostMessageW(visible, WM_LBUTTONUP, 0, 0) }, 0);
            let start = Instant::now();
            let mut released = pressed;
            while released.0 <= pressed.0 && start.elapsed() < Duration::from_millis(300) {
                pump();
                thread::sleep(Duration::from_millis(16));
                released = marker(visible);
            }
            assert!(
                released.0 > pressed.0,
                "marker did not restore on release: {pressed:?} -> {released:?}"
            );
            assert_eq!(released.1, pressed.1);
            assert_eq!(external.take_action().action, CandidateAction::None);
            println!(
                "marker feedback: pressed={pressed:?}, released={released:?}, restore_ms={:.1}",
                start.elapsed().as_secs_f64() * 1000.0
            );
            // Re-run single-click without waiting for a new highlight paint.
            let (base_content, status, style) = crate::graphics::remote::model::model(&s).unwrap();
            let req = || ExternalDrawRequest {
                hwnd: client.hwnd(),
                anchor,
                work,
                dpi,
                mode: owned_mode,
            };
            assert!(external.submit(&base_content, &status, &style, req()));
            let base_id = external.latest_id();
            wait(
                || {
                    external
                        .shown()
                        .is_some_and(|s| s.id == base_id && s.visible)
                },
                "restore initial highlight",
            );
            // SAFETY: value-only message to the live fixture HWND.
            assert_ne!(unsafe { PostMessageW(visible, WM_LBUTTONDOWN, 1, lp) }, 0);
            wait(
                || {
                    let action = external.take_action();
                    action.action == CandidateAction::Highlight && action.index == 1
                },
                "second click highlight",
            );
            assert!(external.submit(&highlighted, &status, &style, req()));
        }
        // SAFETY: release to the fixture candidate HWND, independent of
        // highlight acknowledgement's paint.
        assert_ne!(unsafe { PostMessageW(visible, WM_LBUTTONUP, 0, lp) }, 0);
        wait(
            || {
                let action = external.take_action();
                if action.action == CandidateAction::None {
                    return false;
                }
                assert_eq!((action.action, action.index), (CandidateAction::Select, 1));
                true
            },
            "one click selects an unhighlighted candidate",
        );
        if interactive {
            assert_eq!(
                // SAFETY: read-only foreground window query.
                unsafe { GetForegroundWindow() },
                foreground.0,
                "candidate did not steal focus"
            );
            let other = create_window(0, WS_VISIBLE, 160, 160);
            // SAFETY: activate only a test-owned window to trigger the production foreground hook.
            unsafe {
                ShowWindow(other.0, SW_SHOW);
                SetForegroundWindow(other.0);
            }
            wait(
                // SAFETY: query foreground identity; fixture window remains live.
                || unsafe { GetForegroundWindow() == other.0 },
                "second fixture receives actual focus",
            );
            wait(
                || owned_visible(worker.as_ref().unwrap().0.id()).is_null(),
                "real foreground switch hides renderer window",
            );
            // SAFETY: restore focus to the test-owned live window.
            unsafe {
                SetForegroundWindow(foreground.0);
            }
            wait(
                // SAFETY: read-only foreground query; compare the fixture identity.
                || unsafe { GetForegroundWindow() == foreground.0 },
                "fixture regained actual focus",
            );
            println!("WINDOW_AB real foreground preservation and hide passed");
        }
        external.hide();
        wait(
            || owned_visible(worker.as_ref().unwrap().0.id()).is_null(),
            "disconnect hides renderer window",
        );
        assert!(external.take_action().action == CandidateAction::None);
        // Same authenticated PID but a different HWND cannot revive a candidate
        // window; exact foreground validation is required in addition to peer PID.
        let different = create_window(0, 0, 100, 100);
        let mut invalid = Presenter::fixture(exe, endpoint, different.0 as usize as u64);
        let s = snapshot(1, 1, dpi);
        let (content, status, style) = crate::graphics::remote::model::model(&s).unwrap();
        assert!(invalid.submit(
            &content,
            &status,
            &style,
            ExternalDrawRequest {
                hwnd: client.hwnd(),
                anchor,
                work,
                dpi,
                mode: owned_mode
            }
        ));
        wait(
            || invalid.shown().is_some_and(|state| !state.visible),
            "foreign foreground HWND rejected",
        );
        assert!(owned_visible(worker.as_ref().unwrap().0.id()).is_null());
        invalid.hide();
        println!(
            "WINDOW_AB geometry parity, one-click selection, disconnect hide and stale foreground rejection passed"
        );
    }
    client.show(SW_HIDE);
}

#[cfg(feature = "renderer-supervisor")]
#[test]
#[ignore = "supervised real renderer-owned candidate window with isolated foreground fixture"]
fn owned_hot_enable_first_frame() {
    use crate::process::RendererProcess;
    use std::os::windows::io::FromRawHandle;
    use weasel_core::render_backend::RendererPriority;
    use windows_sys::Win32::System::{
        Pipes::GetNamedPipeServerProcessId,
        Threading::{OpenProcess, SYNCHRONIZATION_SYNCHRONIZE, WaitForSingleObject},
    };
    let _sta = crate::process::Sta::new().unwrap();
    let foreground = create_window(WS_EX_NOACTIVATE, 0, 800, 600);
    let foreground_id = foreground.0 as usize as u64;
    let anchor = Rect {
        left: 100,
        top: 100,
        right: 102,
        bottom: 125,
    };
    let work = panel::monitor_area(anchor).work;
    let dpi = panel::window_dpi(foreground.0 as isize).y as u32;
    let client = panel::new_panel_host();
    assert!(client.create_with_handler(0, false, std::rc::Rc::new(|_, _, _, _| {})));
    let exe = std::env::current_exe().unwrap().canonicalize().unwrap();
    let launch_exe = exe.clone();
    let nonce = u64::from(std::process::id()) * 100 + 97;
    let endpoint = format!(
        "{}-fixture-{nonce}",
        crate::graphics::independent::endpoint_name().unwrap()
    );
    let temp = tempfile::tempdir().unwrap();
    let directory = temp.path().to_owned();
    let supervisor = RendererProcess::start_fixture(0, move |mode, _priority| {
        let mut command = Command::new(&launch_exe);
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
            .env("WEASEL_TEST_FOREGROUND_WINDOW", foreground_id.to_string())
            .env("TEMP", &directory);
        command
    })
    .unwrap();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let _enter = rt.enter();
    let s = snapshot(1, 1, dpi);
    let (content, status, style) = crate::graphics::remote::model::model(&s).unwrap();
    for (mode, backend) in [(17, "D2D"), (26, "WARP"), (19, "DX12"), (24, "Vulkan")] {
        assert!(ClientOptions::new().open(&endpoint).is_err());
        let mut external = Presenter::fixture(exe.clone(), endpoint.clone(), foreground_id);
        let submit = |external: &mut Presenter| {
            external.submit(
                &content,
                &status,
                &style,
                ExternalDrawRequest {
                    hwnd: client.hwnd(),
                    anchor,
                    work,
                    dpi,
                    mode,
                },
            )
        };
        assert!(submit(&mut external));
        let first = external.latest_id().unwrap();
        thread::sleep(Duration::from_millis(150));
        assert!(external.shown().is_none());
        assert!(submit(&mut external));
        assert_eq!(
            external.latest_id(),
            Some(first),
            "initial pipe wait replaced the submitted candidate"
        );
        let start = Instant::now();
        supervisor
            .reconfigure(mode, RendererPriority::AboveNormal)
            .unwrap();
        wait(
            || {
                external
                    .shown()
                    .is_some_and(|state| state.visible && state.id == Some(first))
            },
            "first owned remote frame after enabling",
        );
        let pipe = ClientOptions::new().open(&endpoint).unwrap();
        let mut pid = 0;
        assert_ne!(
            // SAFETY: fixture pipe handle and writable PID output.
            unsafe { GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut pid) },
            0
        );
        assert!(
            !owned_visible(pid).is_null(),
            "renderer-owned window not actually visible"
        );
        println!(
            "owned {backend}: hot enable to first frame {:?}",
            start.elapsed()
        );
        // SAFETY: child PID authenticated by the test pipe; synchronize only.
        let child = unsafe { OpenProcess(SYNCHRONIZATION_SYNCHRONIZE, 0, pid) };
        assert!(!child.is_null());
        // SAFETY: successful process open transfers ownership.
        let child = unsafe { std::os::windows::io::OwnedHandle::from_raw_handle(child) };
        drop(pipe);
        external.hide();
        supervisor
            .reconfigure(0, RendererPriority::AboveNormal)
            .unwrap();
        assert_eq!(
            // SAFETY: live isolated child handle through wait.
            unsafe { WaitForSingleObject(child.as_raw_handle(), 5000) },
            windows_sys::Win32::Foundation::WAIT_OBJECT_0
        );
        assert!(owned_visible(pid).is_null());
    }
}

#[test]
#[ignore = "isolated renderer window benchmark subprocess"]
fn owned_fixture_child() {
    let nonce = std::env::var("WEASEL_TEST_NONCE").unwrap().parse().unwrap();
    let mode = std::env::var("WEASEL_TEST_MODE").unwrap().parse().unwrap();
    crate::graphics::independent::run_warm_fixture_endpoint(nonce, mode).unwrap();
}

mod multihost;

mod popup;
