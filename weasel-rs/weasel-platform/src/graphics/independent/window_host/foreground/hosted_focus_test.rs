//! Real cross-process HWND hierarchy without taking keyboard focus.
use super::*;
use std::{
    path::PathBuf,
    process::{Child, Command},
    time::Instant,
};

struct TestWindow(HWND);
impl Drop for TestWindow {
    fn drop(&mut self) {
        // SAFETY: the HWND was created on this test thread.
        unsafe {
            DestroyWindow(self.0);
        }
    }
}

fn window(parent: HWND, style: u32) -> TestWindow {
    let class = [
        b'S' as u16,
        b'T' as u16,
        b'A' as u16,
        b'T' as u16,
        b'I' as u16,
        b'C' as u16,
        0,
    ];
    // SAFETY: system STATIC class, a live test parent or null for a top-level
    // window, and no custom creation data. Neither window is made visible.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_NOPARENTNOTIFY,
            class.as_ptr(),
            std::ptr::null(),
            style,
            0,
            0,
            100,
            100,
            parent,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        )
    };
    assert!(!hwnd.is_null(), "{}", std::io::Error::last_os_error());
    TestWindow(hwnd)
}

struct TestChild(Child);
impl Drop for TestChild {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn authenticated_child_not_outer_frame_owns_input_target() {
    let root = window(std::ptr::null_mut(), WS_POPUP);
    let unrelated = window(std::ptr::null_mut(), WS_POPUP);
    let temp = tempfile::tempdir().unwrap();
    let ready = temp.path().join("child-hwnd");
    let mut child = TestChild(
        Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "graphics::independent::window_host::foreground::hosted_focus_test::hosted_child",
                "--ignored",
                "--nocapture",
            ])
            .env("WEASEL_TEST_HOSTED_PARENT", (root.0 as usize).to_string())
            .env("WEASEL_TEST_HOSTED_READY", &ready)
            .spawn()
            .unwrap(),
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    let focus = loop {
        if let Ok(value) = std::fs::read_to_string(&ready)
            && let Ok(hwnd) = value.parse::<usize>()
        {
            break hwnd as HWND;
        }
        assert!(
            child.0.try_wait().unwrap().is_none(),
            "child exited before publishing HWND"
        );
        assert!(Instant::now() < deadline, "child HWND startup deadline");
        let mut msg = MSG::default();
        // SAFETY: pump only this thread's fixture queue while the child creates its HWND.
        unsafe {
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        thread::sleep(Duration::from_millis(5));
    };
    let root_id = root.0 as usize as u64;
    let target = target_for_windows(root.0, focus).expect("real cross-process descendant");
    assert!(target.accepts(root_id, child.0.id()));
    assert!(!target.accepts(root_id, std::process::id()));
    assert!(target_for_windows(unrelated.0, focus).is_none());
    assert_ne!(Some(target), target_for_windows(root.0, root.0));
}

#[test]
#[ignore = "spawned only by the isolated cross-process focus fixture"]
fn hosted_child() {
    let parent = std::env::var("WEASEL_TEST_HOSTED_PARENT")
        .unwrap()
        .parse::<usize>()
        .unwrap() as HWND;
    let ready = PathBuf::from(std::env::var_os("WEASEL_TEST_HOSTED_READY").unwrap());
    let child = window(parent, WS_CHILD);
    std::fs::write(&ready, (child.0 as usize).to_string()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut msg = MSG::default();
    while Instant::now() < deadline {
        // SAFETY: dispatch the child fixture's own queue until the parent terminates it.
        unsafe {
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
#[ignore = "read-only latency comparison on an active Windows desktop"]
fn focus_gate_ab() {
    let target = focus_target().expect("requires foreground keyboard focus");
    let old = || {
        // SAFETY: read-only Win32 window identities; matches the previous eligibility check.
        let foreground = unsafe { GetForegroundWindow() };
        let pid = window_pid(foreground);
        // SAFETY: read-only recheck of the foreground window identity.
        target.accepts(unsafe { GetForegroundWindow() } as usize as u64, pid)
    };
    let new = || focus_target() == Some(target);
    assert!(
        old() && new(),
        "run on an ordinary foreground app, not a cross-process host"
    );
    let mut baseline = Vec::with_capacity(20_000);
    let mut candidate = Vec::with_capacity(20_000);
    let mut measure = |first: bool| {
        if first {
            let at = Instant::now();
            let a = std::hint::black_box(old());
            let before = at.elapsed().as_nanos();
            let at = Instant::now();
            let b = std::hint::black_box(new());
            let after = at.elapsed().as_nanos();
            if a && b {
                baseline.push(before);
                candidate.push(after);
            }
        } else {
            let at = Instant::now();
            let b = std::hint::black_box(new());
            let after = at.elapsed().as_nanos();
            let at = Instant::now();
            let a = std::hint::black_box(old());
            let before = at.elapsed().as_nanos();
            if a && b {
                baseline.push(before);
                candidate.push(after);
            }
        }
    };
    for i in 0..20_000 {
        measure(i % 2 == 0);
    }
    assert!(
        baseline.len() >= 19_000,
        "desktop focus changed during comparison"
    );
    for (label, values) in [("baseline", &mut baseline), ("candidate", &mut candidate)] {
        values.sort_unstable();
        let n = values.len();
        println!(
            "FOCUS_GATE_AB {label} n={n} median_ns={} p95_ns={} p99_ns={} max_ns={}",
            values[n / 2],
            values[n * 95 / 100],
            values[n * 99 / 100],
            values[n - 1]
        );
    }
}
