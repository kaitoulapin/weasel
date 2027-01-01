//! An actual owned topmost popup on the fixture frontend, competing with
//! the unowned candidate HWND of a separate renderer process.
use super::*;

fn popup(owner: HWND, bounds: RECT) -> TestWindow {
    let class: Vec<u16> = "STATIC".encode_utf16().chain([0]).collect();
    // SAFETY: system class, test-owned parent and physical rectangle.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            class.as_ptr(),
            std::ptr::null(),
            WS_POPUP,
            bounds.left,
            bounds.top,
            bounds.right - bounds.left,
            bounds.bottom - bounds.top,
            owner,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    assert!(!hwnd.is_null());
    TestWindow(hwnd)
}
fn above(upper: HWND, lower: HWND) -> bool {
    // SAFETY: read-only stacking-order walk over live fixture HWNDs.
    unsafe {
        let mut hwnd = GetWindow(lower, GW_HWNDPREV);
        for _ in 0..256 {
            if hwnd == upper {
                return true;
            }
            if hwnd.is_null() {
                return false;
            }
            hwnd = GetWindow(hwnd, GW_HWNDPREV);
        }
    }
    false
}
fn raise(window: &TestWindow) {
    assert_ne!(
        // SAFETY: raise only our test window without activating or moving it.
        unsafe {
            SetWindowPos(
                window.0,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
        },
        0
    );
}

pub(super) fn verify(owner: HWND, candidate: HWND) {
    let bounds = rect(candidate);
    // SAFETY: read-only OS query, no foreground change by the fixtures.
    let focus = unsafe { GetForegroundWindow() };
    let mut elapsed = Vec::new();
    for _ in 0..16 {
        let list = popup(owner, bounds);
        let tooltip = popup(list.0, bounds);
        let now = Instant::now();
        raise(&list);
        raise(&tooltip);
        wait(
            || above(candidate, tooltip.0) && above(candidate, list.0),
            "owned topmost list and tooltip must not obscure candidate",
        );
        elapsed.push(now.elapsed().as_secs_f64() * 1000.0);
        // SAFETY: read-only query. The candidate must not activate itself.
        assert_eq!(unsafe { GetForegroundWindow() }, focus);
    }
    // An unrelated topmost popup, even one created by the authenticated
    // frontend process, is not part of the focused owner's window group.
    let foreign = popup(std::ptr::null_mut(), bounds);
    raise(&foreign);
    thread::sleep(Duration::from_millis(200));
    pump();
    assert!(above(foreign.0, candidate), "raised above unrelated popup");
    drop(foreign);
    elapsed.sort_by(f64::total_cmp);
    println!(
        "POPUP_AB 16/16 recovered; p95_ms={:.3}, max_ms={:.3}",
        elapsed[elapsed.len() * 95 / 100],
        elapsed[elapsed.len() - 1]
    );
}
