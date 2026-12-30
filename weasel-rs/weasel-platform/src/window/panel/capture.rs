//! Capture is only called by the user-enabled candidate click action.
//! GDI selections, bitmaps, device contexts and the clipboard are scoped.
use super::PanelHost;
use std::ptr::null_mut;
use weasel_core::candidate::layout::Rect;
use windows_sys::Win32::{
    Foundation::POINT,
    Graphics::Gdi::*,
    System::{
        DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
        Ole::CF_BITMAP,
    },
};
struct ScreenDC(HDC);
impl Drop for ScreenDC {
    fn drop(&mut self) {
        // SAFETY: paired with GetDC(NULL).
        unsafe {
            ReleaseDC(null_mut(), self.0);
        }
    }
}
struct MemoryDC(HDC);
impl Drop for MemoryDC {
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
        if !self.0.is_null() {
            // SAFETY: bitmap is no longer selected into a DC.
            unsafe {
                DeleteObject(self.0);
            }
        }
    }
}
struct Selection {
    dc: HDC,
    previous: HGDIOBJ,
}
impl Drop for Selection {
    fn drop(&mut self) {
        // SAFETY: restore the previous selection before bitmap/DC teardown.
        unsafe {
            SelectObject(self.dc, self.previous);
        }
    }
}
struct Clipboard;
impl Drop for Clipboard {
    fn drop(&mut self) {
        // SAFETY: paired with OpenClipboard on this same thread.
        unsafe {
            CloseClipboard();
        }
    }
}
impl PanelHost {
    pub fn capture_rect(&self, rect: Rect) -> bool {
        let state = self.0.clone();
        let hwnd = state.hwnd.get();
        if hwnd.is_null()
            || !state.correct_thread()
            || rect.right <= rect.left
            || rect.bottom <= rect.top
        {
            return false;
        }
        let mut corners = [
            POINT {
                x: rect.left,
                y: rect.top,
            },
            POINT {
                x: rect.right,
                y: rect.bottom,
            },
        ];
        // SAFETY: MapWindowPoints copies two client corners into desktop coordinates.
        unsafe {
            MapWindowPoints(hwnd, null_mut(), corners.as_mut_ptr(), 2);
        }
        let (w, h) = (corners[1].x - corners[0].x, corners[1].y - corners[0].y);
        if w <= 0 || h <= 0 {
            return false;
        }
        // SAFETY: acquire screen DC, memory DC and bitmap; RAII guards release
        // immediately on failure. The clipboard is only opened after capture.
        unsafe {
            let dc = GetDC(null_mut());
            if dc.is_null() {
                return false;
            }
            let screen = ScreenDC(dc);
            let dc = CreateCompatibleDC(screen.0);
            if dc.is_null() {
                return false;
            }
            let memory = MemoryDC(dc);
            let bitmap = CreateCompatibleBitmap(screen.0, w, h);
            if bitmap.is_null() {
                return false;
            }
            let mut bitmap = Bitmap(bitmap);
            {
                let prior = SelectObject(memory.0, bitmap.0);
                if prior.is_null() || prior as isize == -1 {
                    return false;
                }
                let _selection = Selection {
                    dc: memory.0,
                    previous: prior,
                };
                if StretchBlt(
                    memory.0,
                    0,
                    0,
                    w,
                    h,
                    screen.0,
                    corners[0].x,
                    corners[0].y,
                    w,
                    h,
                    SRCCOPY,
                ) == 0
                {
                    return false;
                }
            }
            if state.hwnd.get() != hwnd || OpenClipboard(hwnd) == 0 {
                return false;
            }
            let _clipboard = Clipboard;
            if EmptyClipboard() == 0 {
                return false;
            }
            if SetClipboardData(CF_BITMAP as u32, bitmap.0).is_null() {
                return false;
            }
            // The system owns the bitmap only after a successful transfer.
            bitmap.0 = null_mut();
            true
        }
    }
}
