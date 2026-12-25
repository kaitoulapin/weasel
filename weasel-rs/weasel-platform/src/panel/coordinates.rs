//! OS queries and window coordinate/capture operations for the candidate host.
use super::{
    PanelHost, State,
    bridge::{CursorLocation, DpiInfo, MonitorArea},
};
use weasel_core::{
    candidate::frame::PointerPoint,
    candidate::layout::{Extent, Rect},
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::*,
    UI::{
        HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI},
        Input::KeyboardAndMouse::{ReleaseCapture, SetCapture},
        WindowsAndMessaging::*,
    },
};
fn rect(value: RECT) -> Rect {
    Rect {
        left: value.left,
        top: value.top,
        right: value.right,
        bottom: value.bottom,
    }
}
fn native(rect: Rect) -> RECT {
    RECT {
        left: rect.left,
        top: rect.top,
        right: rect.right,
        bottom: rect.bottom,
    }
}
pub fn cursor_location() -> CursorLocation {
    let mut point = POINT::default();
    // SAFETY: writable point for the current desktop cursor query.
    let valid = unsafe { GetCursorPos(&mut point) } != 0;
    CursorLocation {
        point: PointerPoint {
            x: point.x,
            y: point.y,
        },
        valid,
    }
}
pub fn icon_size() -> i32 {
    // SAFETY: read-only system metrics query.
    unsafe { GetSystemMetrics(SM_CXICON) }
}
pub fn monitor_area(position: Rect) -> MonitorArea {
    let r = native(position);
    // SAFETY: initialized rectangle and valid monitor option.
    let monitor = unsafe { MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST) };
    monitor_info(monitor)
}
fn monitor_info(monitor: HMONITOR) -> MonitorArea {
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: monitor was returned by Win32, info has the required size.
    let valid = !monitor.is_null() && unsafe { GetMonitorInfoW(monitor, &mut info) } != 0;
    MonitorArea {
        monitor: monitor as isize,
        work: rect(info.rcWork),
        valid,
    }
}
pub fn window_dpi(hwnd: isize) -> DpiInfo {
    let hwnd = hwnd as HWND;
    if hwnd.is_null() {
        return DpiInfo { x: 96.0, y: 96.0 };
    }
    // SAFETY: both queries validate the numeric borrowed HWND.
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi != 0 {
        return DpiInfo {
            x: dpi as f32,
            y: dpi as f32,
        };
    }
    let (mut x, mut y) = (0, 0);
    // SAFETY: monitor query and writable DPI outputs.
    unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if !monitor.is_null() {
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y);
        }
    }
    if y == 0 {
        DpiInfo { x: 96.0, y: 96.0 }
    } else {
        DpiInfo {
            x: x as f32,
            y: y as f32,
        }
    }
}
#[derive(Clone, Copy)]
pub(super) struct Drag {
    cursor: PointerPoint,
    window: Rect,
}
impl State {
    pub(super) fn reset_drag(&self) {
        self.drag.set(None);
    }
}
impl PanelHost {
    pub fn client_rect(&self) -> Rect {
        let mut r = RECT::default();
        // SAFETY: Win32 validates the borrowed HWND and writes r.
        unsafe {
            GetClientRect(self.0.hwnd.get(), &mut r);
        }
        rect(r)
    }
    pub fn window_rect(&self) -> Rect {
        let mut r = RECT::default();
        // SAFETY: Win32 validates the borrowed HWND and writes r.
        unsafe {
            GetWindowRect(self.0.hwnd.get(), &mut r);
        }
        rect(r)
    }
    pub fn screen_point(&self, point: PointerPoint) -> PointerPoint {
        let mut p = POINT {
            x: point.x,
            y: point.y,
        };
        // SAFETY: coordinate conversion for the owned HWND, writing one point.
        unsafe {
            ClientToScreen(self.0.hwnd.get(), &mut p);
        }
        PointerPoint { x: p.x, y: p.y }
    }
    pub fn reposition_preview(&self, parent: isize, size: Extent) -> bool {
        let parent = parent as HWND;
        let mut r = RECT::default();
        // SAFETY: GetWindowRect validates the borrowed parent HWND.
        if unsafe { GetWindowRect(parent, &mut r) } == 0 {
            return false;
        }
        let mut x = r.left + (r.right - r.left - size.width) / 2;
        let mut y = r.top - size.height;
        // SAFETY: read-only nearest monitor query.
        let area = monitor_info(unsafe { MonitorFromWindow(parent, MONITOR_DEFAULTTONEAREST) });
        if area.valid {
            let w = area.work;
            if y < w.top {
                y = r.bottom;
            }
            x = x.clamp(w.left, w.left.max(w.right - size.width));
            y = y.clamp(w.top, w.top.max(w.bottom - size.height));
        }
        self.place(x, y, true);
        true
    }
    pub fn begin_drag(&self) -> bool {
        let state = self.0.clone();
        let hwnd = state.hwnd.get();
        let cursor = cursor_location();
        if hwnd.is_null() || !state.correct_thread() || !cursor.valid {
            return false;
        }
        state.drag.set(Some(Drag {
            cursor: cursor.point,
            window: self.window_rect(),
        }));
        // SAFETY: the popup belongs to this thread. State is retained
        // across any synchronous capture notifications.
        unsafe {
            SetCapture(hwnd);
        }
        true
    }
    pub fn move_drag(&self) {
        let state = self.0.clone();
        let Some(drag) = state.drag.get() else {
            return;
        };
        let cursor = cursor_location();
        if !cursor.valid || state.hwnd.get().is_null() {
            return;
        }
        let dx = cursor.point.x - drag.cursor.x;
        let dy = cursor.point.y - drag.cursor.y;
        // SAFETY: reentrant placement of the owned live window, no mutable borrow.
        unsafe {
            SetWindowPos(
                state.hwnd.get(),
                std::ptr::null_mut(),
                drag.window.left + dx,
                drag.window.top + dy,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
    }
    pub fn end_drag(&self) -> bool {
        let state = self.0.clone();
        let Some(drag) = state.drag.take() else {
            return false;
        };
        // SAFETY: capture was acquired on the current UI thread.
        unsafe {
            ReleaseCapture();
        }
        let cursor = cursor_location();
        if !cursor.valid {
            return false;
        }
        let dx = cursor.point.x - drag.cursor.x;
        let dy = cursor.point.y - drag.cursor.y;
        // SAFETY: same thresholds as the original Win32 drag handler.
        let (cx, cy) = unsafe { (GetSystemMetrics(SM_CXDRAG), GetSystemMetrics(SM_CYDRAG)) };
        dx > -cx && dx < cx && dy > -cy && dy < cy
    }
    pub fn apply_dpi_rect(&self, r: Rect) {
        let state = self.0.clone();
        let hwnd = state.hwnd.get();
        if hwnd.is_null() {
            return;
        }
        // SAFETY: the native host copied the transient WM_DPICHANGED RECT
        // before entering this call.
        unsafe {
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW,
            );
        }
    }
}
