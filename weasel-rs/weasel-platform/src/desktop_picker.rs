//! The desktop picker captures one GDI snapshot only in memory.
use crate::window::owned::{Background, Context, Cursor, Handler, OwnedWindow, WindowSpec};
use std::{cell::Cell, io, marker::PhantomData, rc::Rc};
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND as TypedHwnd},
        Graphics::Gdi::{
            BeginPaint, BitBlt, CAPTUREBLT, CLR_INVALID, CreateCompatibleBitmap,
            CreateCompatibleDC, DeleteDC, EndPaint, GetDC, GetPixel, HBITMAP, HDC, HGDIOBJ,
            PAINTSTRUCT, ReleaseDC, SRCCOPY, SelectObject,
        },
    },
    core::Owned,
};
use windows_sys::Win32::{
    Foundation::{LPARAM, LRESULT, POINT, WPARAM},
    UI::{
        HiDpi::{
            DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            SetThreadDpiAwarenessContext,
        },
        Input::KeyboardAndMouse::VK_ESCAPE,
        WindowsAndMessaging::{
            GetCursorPos, GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
            SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, WA_INACTIVE, WM_ACTIVATE, WM_CLOSE,
            WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_PAINT, WM_RBUTTONUP,
            WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
        },
    },
};

struct DpiGuard(DPI_AWARENESS_CONTEXT, PhantomData<Rc<()>>);
impl DpiGuard {
    fn new() -> io::Result<Self> {
        // SAFETY: change only the current thread's DPI context and save its old value.
        let previous =
            unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        if previous.is_null() {
            Err(io::Error::last_os_error())
        } else {
            Ok(Self(previous, PhantomData))
        }
    }
}
impl Drop for DpiGuard {
    fn drop(&mut self) {
        // SAFETY: the previous context is from this same thread.
        unsafe {
            SetThreadDpiAwarenessContext(self.0);
        }
    }
}

struct ScreenDc(HDC);
impl ScreenDc {
    fn new() -> io::Result<Self> {
        // SAFETY: null HWND requests the desktop DC; it is released by Drop.
        let dc = unsafe { GetDC(None) };
        if dc.is_invalid() {
            Err(io::Error::last_os_error())
        } else {
            Ok(Self(dc))
        }
    }
}
impl Drop for ScreenDc {
    fn drop(&mut self) {
        // SAFETY: acquired with GetDC(None) on this thread.
        unsafe {
            ReleaseDC(None, self.0);
        }
    }
}

struct MemoryDc(HDC);
impl MemoryDc {
    fn new(screen: &ScreenDc) -> io::Result<Self> {
        // SAFETY: the screen DC is valid for the duration of the call.
        let dc = unsafe { CreateCompatibleDC(Some(screen.0)) };
        if dc.is_invalid() {
            Err(io::Error::last_os_error())
        } else {
            Ok(Self(dc))
        }
    }
}
impl Drop for MemoryDc {
    fn drop(&mut self) {
        // SAFETY: acquired by CreateCompatibleDC, not GetDC.
        unsafe {
            let _ = DeleteDC(self.0);
        }
    }
}

struct Snapshot {
    // Drop restores the previous object, then drops the DC before the bitmap
    // so even a failed SelectObject restore cannot leave a selected bitmap.
    dc: MemoryDc,
    _bitmap: Owned<HBITMAP>,
    previous: HGDIOBJ,
}
impl Snapshot {
    fn new(screen: &ScreenDc, width: i32, height: i32) -> io::Result<Self> {
        let dc = MemoryDc::new(screen)?;
        // SAFETY: valid screen DC and positive, checked dimensions.
        let bitmap = unsafe { CreateCompatibleBitmap(screen.0, width, height) };
        if bitmap.is_invalid() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: freshly created bitmap belongs exclusively to this owner.
        let bitmap = unsafe { Owned::new(bitmap) };
        // SAFETY: the compatible DC and bitmap are live and compatible.
        let previous = unsafe { SelectObject(dc.0, (*bitmap).into()) };
        if previous.is_invalid() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            dc,
            _bitmap: bitmap,
            previous,
        })
    }

    fn capture(screen: &ScreenDc, bounds: Bounds) -> io::Result<Self> {
        let snapshot = Self::new(screen, bounds.width, bounds.height)?;
        snapshot.copy_from(screen.0, bounds)?;
        Ok(snapshot)
    }

    fn copy_from(&self, source: HDC, bounds: Bounds) -> io::Result<()> {
        // SAFETY: source and destination DCs are live; the destination bitmap
        // has the exact checked dimensions. Nothing is written to disk.
        Ok(unsafe {
            BitBlt(
                self.dc.0,
                0,
                0,
                bounds.width,
                bounds.height,
                Some(source),
                bounds.x,
                bounds.y,
                SRCCOPY | CAPTUREBLT,
            )
        }?)
    }

    fn pixel(&self, x: i32, y: i32) -> Option<u32> {
        // SAFETY: this memory DC owns its selected bitmap.
        let color = unsafe { GetPixel(self.dc.0, x, y) };
        color_to_abgr(color)
    }
}
impl Drop for Snapshot {
    fn drop(&mut self) {
        // SAFETY: previous was returned by SelectObject for this DC.
        unsafe {
            SelectObject(self.dc.0, self.previous);
        }
    }
}

struct Paint {
    hwnd: TypedHwnd,
    data: PAINTSTRUCT,
    dc: HDC,
}
impl Paint {
    fn new(hwnd: TypedHwnd) -> Option<Self> {
        let mut data = PAINTSTRUCT::default();
        // SAFETY: caller handles WM_PAINT for this live window; output is valid.
        let dc = unsafe { BeginPaint(hwnd, &mut data) };
        if dc.is_invalid() {
            None
        } else {
            Some(Self { hwnd, data, dc })
        }
    }
}
impl Drop for Paint {
    fn drop(&mut self) {
        // SAFETY: this paint session was returned by BeginPaint for this HWND.
        unsafe {
            let _ = EndPaint(self.hwnd, &self.data);
        }
    }
}

#[derive(Clone, Copy)]
struct Bounds {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}
impl Bounds {
    fn desktop() -> io::Result<Self> {
        // SAFETY: these are read-only system metrics in the current DPI context.
        let bounds = unsafe {
            Self {
                x: GetSystemMetrics(SM_XVIRTUALSCREEN),
                y: GetSystemMetrics(SM_YVIRTUALSCREEN),
                width: GetSystemMetrics(SM_CXVIRTUALSCREEN),
                height: GetSystemMetrics(SM_CYVIRTUALSCREEN),
            }
        };
        if bounds.width <= 0 || bounds.height <= 0 {
            return Err(io::Error::other("invalid desktop size"));
        }
        Ok(bounds)
    }

    fn relative(self, point: POINT) -> Option<(i32, i32)> {
        let x = point.x.checked_sub(self.x)?;
        let y = point.y.checked_sub(self.y)?;
        (x >= 0 && y >= 0 && x < self.width && y < self.height).then_some((x, y))
    }

    fn spec(self) -> WindowSpec<'static> {
        WindowSpec {
            class: "WeaselDesktopColorPicker",
            title: None,
            class_style: 0,
            background: Background::None,
            cursor: Cursor::Crosshair,
            ex_style: WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            style: WS_POPUP,
            x: self.x,
            y: self.y,
            width: self.width,
            height: self.height,
        }
    }
}

fn color_to_abgr(color: COLORREF) -> Option<u32> {
    (color.0 != CLR_INVALID).then_some(0xff000000 | color.0)
}

struct Picker {
    bounds: Bounds,
    snapshot: Snapshot,
    picked: Cell<Option<u32>>,
}
impl Picker {
    fn sample(&self, point: POINT) {
        if let Some((x, y)) = self.bounds.relative(point) {
            self.picked.set(self.snapshot.pixel(x, y));
        }
    }
}
impl Handler for Picker {
    fn message(
        &self,
        window: &Context<Self>,
        message: u32,
        wparam: WPARAM,
        _lparam: LPARAM,
    ) -> Option<LRESULT> {
        match message {
            WM_ERASEBKGND => return Some(1),
            WM_PAINT => {
                if let Some(paint) = Paint::new(TypedHwnd(window.hwnd())) {
                    let r = paint.data.rcPaint;
                    // SAFETY: both the paint DC and captured memory DC live for the call.
                    let _ = unsafe {
                        BitBlt(
                            paint.dc,
                            r.left,
                            r.top,
                            r.right - r.left,
                            r.bottom - r.top,
                            Some(self.snapshot.dc.0),
                            r.left,
                            r.top,
                            SRCCOPY,
                        )
                    };
                }
            }
            WM_LBUTTONDOWN => {
                let mut point = POINT::default();
                // SAFETY: point is a writable POINT; no mouse events are synthesized.
                if unsafe { GetCursorPos(&mut point) } != 0 {
                    self.sample(point);
                }
                // The overlay stays alive through mouse-up to prevent click-through.
            }
            WM_LBUTTONUP | WM_RBUTTONUP | WM_CLOSE => window.close(),
            WM_KEYDOWN if wparam == usize::from(VK_ESCAPE) => {
                self.picked.set(None);
                window.close();
            }
            WM_ACTIVATE if wparam & 0xffff == WA_INACTIVE as usize && !window.closing() => {
                self.picked.set(None);
                window.close();
            }
            _ => return None,
        }
        Some(0)
    }
}

/// Block in a temporary foreground picker; return ABGR or None when cancelled.
pub fn pick() -> io::Result<Option<u32>> {
    let _dpi = DpiGuard::new()?;
    let bounds = Bounds::desktop()?;
    let snapshot = Snapshot::capture(&ScreenDc::new()?, bounds)?;
    let picker = Picker {
        bounds,
        snapshot,
        picked: Cell::new(None),
    };
    let window = OwnedWindow::create(bounds.spec(), picker)?;
    window.show_foreground()?;
    if !window.run_nested()? {
        return Ok(None);
    }
    Ok(window.handler().picked.get())
}

#[cfg(test)]
mod tests;
