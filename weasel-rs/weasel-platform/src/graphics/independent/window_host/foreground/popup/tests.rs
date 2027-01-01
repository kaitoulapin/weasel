//! Window policy regression without activation, IPC or a graphics device.
use super::*;

struct Window(HWND);
impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: only the test thread owns these HWNDs.
        unsafe { DestroyWindow(self.0) };
    }
}
fn window(owner: HWND, x: i32, y: i32, topmost: bool) -> Window {
    let class: Vec<u16> = "STATIC".encode_utf16().chain([0]).collect();
    // SAFETY: builtin class and live fixture owner, with no create data.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | if topmost { WS_EX_TOPMOST } else { 0 },
            class.as_ptr(),
            std::ptr::null(),
            WS_POPUP,
            x,
            y,
            100,
            100,
            owner,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    assert!(!hwnd.is_null());
    Window(hwnd)
}
fn raise(hwnd: &Window) {
    assert_ne!(
        // SAFETY: manipulate only the test-owned window without activation.
        unsafe {
            SetWindowPos(
                hwnd.0,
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

#[test]
fn only_overlapping_topmost_popups_of_active_owner_can_trigger_recovery() {
    let null = std::ptr::null_mut();
    // Keep the entire fixture away from the visible desktop.
    let root = window(null, -10000, -10000, false);
    let active = window(root.0, -10000, -10000, false);
    let panel = window(null, -10000, -10000, true);
    let list = window(active.0, -10000, -10000, true);
    let tooltip = window(list.0, -10000, -10000, true);
    let disjoint = window(active.0, -11000, -11000, true);
    let foreign = window(root.0, -10000, -10000, true);
    let target = target_for_windows(active.0, active.0).unwrap();
    let occluded = || host_popup_occludes(panel.0 as isize, target);
    assert!(!occluded()); // hidden candidate
    raise(&panel);
    assert!(!occluded());
    raise(&disjoint);
    assert!(!occluded());
    raise(&list);
    raise(&tooltip);
    assert!(occluded());
    raise(&foreign);
    assert!(!occluded(), "must not cross a sibling modal/window group");
    drop(foreign);
    assert!(occluded());
    raise(&panel);
    assert!(!occluded(), "must not keep raising an unobscured candidate");
}

#[test]
fn rectangle_edges_do_not_count_as_occlusion() {
    let a = RECT {
        left: 0,
        top: 0,
        right: 10,
        bottom: 10,
    };
    let b = RECT {
        left: 10,
        top: 0,
        right: 20,
        bottom: 10,
    };
    assert!(!intersects(a, b));
    assert!(intersects(a, RECT { left: 9, ..b }));
}
