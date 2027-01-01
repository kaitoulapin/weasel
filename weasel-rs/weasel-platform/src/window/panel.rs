//! Candidate window class, HWND, timers and message routing. The existing
//! TSF callback adapter is weakly owned; Windows can re-enter the adapter at
//! any time. No mutable borrow or mutex survives into a window procedure.
use std::{
    cell::{Cell, RefCell},
    panic::{AssertUnwindSafe, catch_unwind},
    ptr::{null, null_mut},
    rc::Rc,
    sync::Mutex,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{
        ERROR_CLASS_ALREADY_EXISTS, GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, SetLastError,
        WPARAM,
    },
    Graphics::Gdi::InvalidateRect,
    System::{
        LibraryLoader::{
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            GetModuleHandleExW,
        },
        Threading::GetCurrentThreadId,
    },
    UI::{
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, GetCapture, ReleaseCapture, VK_LBUTTON, VK_RBUTTON,
        },
        WindowsAndMessaging::*,
    },
};

pub use crate::ffi::panel::bridge;

use bridge::Event;
mod coordinates;
use coordinates::Drag;
pub use coordinates::{cursor_location, icon_size, monitor_area, window_dpi};
mod capture;
const REFRESH: u32 = WM_APP + 1;
const REMOTE_FRAME: u32 = WM_APP + 2;
const CLICK_TIMER: usize = 20241209;
const HIDE_TIMER: usize = 20241107;
mod class;
use crate::window::dpi::DpiScope;
use class::{CLASS, ClassLease};
type Handler = Rc<dyn Fn(Event, isize, usize, isize)>;

// A non-activating candidate window cannot rely on capture for releases
// outside its bounds. Observe the physical button only during a real press,
// without a global hook or changing focus. WM_LBUTTONUP takes precedence.
#[derive(Clone, Copy)]
struct ClickWatch {
    deadline: Instant,
    physical: bool,
    restored: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ClickTick {
    Wait,
    Restore,
    Released,
}
impl ClickWatch {
    fn tick(&mut self, now: Instant, down: bool) -> ClickTick {
        if self.physical && !down {
            ClickTick::Released
        } else if !self.restored && now >= self.deadline {
            self.restored = true;
            ClickTick::Restore
        } else {
            ClickTick::Wait
        }
    }
}
fn primary_button_down() -> bool {
    // SAFETY: read-only physical state of the primary mouse button, respecting
    // swapped button configuration; no hook or system setting is modified.
    unsafe {
        let key = if GetSystemMetrics(SM_SWAPBUTTON) != 0 {
            VK_RBUTTON
        } else {
            VK_LBUTTON
        };
        GetAsyncKeyState(i32::from(key)) < 0
    }
}

struct State {
    thread: u32,
    hwnd: Cell<HWND>,
    lease: RefCell<Option<ClassLease>>,
    dispatch: RefCell<Option<Handler>>,
    creating: Cell<bool>,
    destroying: Cell<bool>,
    pending: Cell<bool>,
    click: Cell<bool>,
    click_watch: Cell<Option<ClickWatch>>,
    auto_hide: Cell<bool>,
    drag: Cell<Option<Drag>>,
    #[cfg(feature = "independent-renderer")]
    glass: Cell<Option<bool>>,
}
impl State {
    fn correct_thread(&self) -> bool {
        // SAFETY: read-only query of current thread.
        unsafe { GetCurrentThreadId() == self.thread }
    }
    fn send(&self, event: Event, hwnd: HWND, wparam: WPARAM, lparam: LPARAM) {
        // Clone callback before calling C++; reentrant destruction may clear
        // the slot and release the last external panel owner.
        let dispatch = self.dispatch.borrow().clone();
        if let Some(handler) = dispatch {
            handler(event, hwnd as isize, wparam, lparam);
        }
    }
    fn cancel(&self, id: usize, slot: &Cell<bool>) {
        let hwnd = self.hwnd.get();
        if slot.replace(false) && !hwnd.is_null() {
            // SAFETY: timer belongs to this HWND on its owner thread.
            unsafe {
                KillTimer(hwnd, id);
            }
        }
    }
    fn clear(&self) {
        self.cancel(CLICK_TIMER, &self.click);
        self.click_watch.set(None);
        self.cancel(HIDE_TIMER, &self.auto_hide);
        self.pending.set(false);
    }
    fn arm(&self, id: usize, slot: &Cell<bool>, milliseconds: u32) {
        if !self.correct_thread() {
            return;
        }
        self.cancel(id, slot);
        let hwnd = self.hwnd.get();
        if !hwnd.is_null() && !self.destroying.get() {
            // SAFETY: timer callback is the window procedure, not a raw
            // Rust closure. HWND is alive on the creating thread.
            slot.set(unsafe { SetTimer(hwnd, id, milliseconds, None) } != 0);
        }
    }
    fn destroy(&self) {
        if !self.correct_thread() || self.hwnd.get().is_null() || self.destroying.replace(true) {
            return;
        }
        self.clear();
        let hwnd = self.hwnd.get();
        // SAFETY: actual HWND owner thread, and a retained Rc survives
        // synchronous WM_DESTROY/WM_NCDESTROY and callbacks.
        unsafe {
            DestroyWindow(hwnd);
        }
        self.destroying.set(false);
    }
}
#[cfg(feature = "independent-renderer")]
fn apply_glass(hwnd: HWND) -> bool {
    use windows_sys::Win32::{Graphics::Dwm::DwmExtendFrameIntoClientArea, UI::Controls::MARGINS};
    let margins = MARGINS {
        cxLeftWidth: -1,
        cxRightWidth: -1,
        cyTopHeight: -1,
        cyBottomHeight: -1,
    };
    // SAFETY: caller owns this live same-thread HWND. DWM borrows margins synchronously.
    unsafe { DwmExtendFrameIntoClientArea(hwnd, &margins) >= 0 }
}
pub struct PanelHost(Rc<State>);
pub fn new_panel_host() -> Box<PanelHost> {
    Box::new(PanelHost(Rc::new(State {
        // SAFETY: read-only thread query.
        thread: unsafe { GetCurrentThreadId() },
        hwnd: Cell::new(null_mut()),
        lease: RefCell::new(None),
        dispatch: RefCell::new(None),
        creating: Cell::new(false),
        destroying: Cell::new(false),
        pending: Cell::new(false),
        click: Cell::new(false),
        click_watch: Cell::new(None),
        auto_hide: Cell::new(false),
        drag: Cell::new(None),
        #[cfg(feature = "independent-renderer")]
        glass: Cell::new(None),
    })))
}
impl PanelHost {
    pub fn hwnd(&self) -> isize {
        self.0.hwnd.get() as isize
    }
    #[cfg(any(feature = "native-bridge", feature = "independent-renderer"))]
    pub(crate) fn visible(&self) -> bool {
        // SAFETY: the host owns this HWND on the current UI thread.
        unsafe { IsWindowVisible(self.hwnd() as HWND) != 0 }
    }
    pub fn is_window(&self) -> bool {
        let hwnd = self.0.hwnd.get();
        // SAFETY: IsWindow validates the numeric HWND.
        !hwnd.is_null() && unsafe { IsWindow(hwnd) } != 0
    }
    pub fn create_with_handler(&self, parent: isize, preview: bool, dispatch: Handler) -> bool {
        self.create_with_redirection(parent, preview, dispatch, false)
    }
    /// Native WSI needs the ordinary redirected HWND. DWM's full glass client
    /// area supplies premultiplied blending for an Inherit Vulkan swapchain.
    #[cfg(feature = "independent-renderer")]
    pub(crate) fn create_vulkan_with_handler(&self, dispatch: Handler) -> bool {
        if !self.create_with_redirection(0, false, dispatch, true) {
            return false;
        }
        let ready = apply_glass(self.hwnd() as HWND);
        self.0.glass.set(Some(ready));
        if !ready {
            self.destroy();
        }
        ready
    }
    #[cfg(feature = "independent-renderer")]
    pub(crate) fn vulkan_glass_ready(&self) -> bool {
        self.0.glass.get() == Some(true)
    }
    fn create_with_redirection(
        &self,
        parent: isize,
        preview: bool,
        dispatch: Handler,
        redirected: bool,
    ) -> bool {
        let state = self.0.clone();
        if !state.correct_thread() || state.destroying.get() {
            return false;
        }
        if !state.hwnd.get().is_null() {
            return true;
        }
        if state.creating.replace(true) {
            return false;
        }
        if state.lease.borrow().is_none() {
            if let Some(lease) = ClassLease::acquire() {
                *state.lease.borrow_mut() = Some(lease);
            } else {
                state.creating.set(false);
                return false;
            }
        }
        let module = state.lease.borrow().as_ref().map_or(null_mut(), |l| l.0);
        *state.dispatch.borrow_mut() = Some(dispatch);
        state.clear();
        let _dpi = DpiScope::new();
        let ex = WS_EX_TOOLWINDOW
            | WS_EX_NOACTIVATE
            | if redirected {
                0
            } else {
                WS_EX_NOREDIRECTIONBITMAP
            }
            | if preview { 0 } else { WS_EX_TOPMOST };
        // SAFETY: the local Rc is alive across synchronous CreateWindowExW.
        // WM_NCCREATE takes an additional reference and NCDESTROY releases it.
        let hwnd = unsafe {
            CreateWindowExW(
                ex,
                CLASS.as_ptr(),
                CLASS.as_ptr(),
                WS_POPUP | WS_CLIPSIBLINGS,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                10,
                10,
                parent as HWND,
                null_mut(),
                module,
                Rc::as_ptr(&state).cast(),
            )
        };
        state.creating.set(false);
        if hwnd.is_null() || state.hwnd.get() != hwnd {
            state.destroy();
            return false;
        }
        true
    }
    pub fn destroy(&self) {
        self.0.clone().destroy();
    }
    pub fn show(&self, command: i32) {
        let state = self.0.clone();
        let hwnd = state.hwnd.get();
        if state.correct_thread() && !hwnd.is_null() {
            // SAFETY: ShowWindow can dispatch; state stays strongly owned,
            // and no mutable borrow is held.
            unsafe {
                ShowWindow(hwnd, command);
            }
        }
    }
    #[cfg(feature = "independent-renderer")]
    /// Reveal the already presented independent frame without activating it.
    pub(crate) fn show_topmost(&self) -> bool {
        let state = self.0.clone();
        let hwnd = state.hwnd.get();
        if !state.correct_thread() || hwnd.is_null() {
            return false;
        }
        // SAFETY: owned HWND; the Rc stays alive across synchronous dispatch.
        unsafe {
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            ) != 0
        }
    }
    pub fn invalidate(&self) {
        let hwnd = self.0.hwnd.get();
        if self.0.correct_thread() && !hwnd.is_null() {
            // SAFETY: owning thread, live HWND, null requests entire client area.
            unsafe {
                InvalidateRect(hwnd, null(), 1);
            }
        }
    }
    pub fn request_refresh(&self) {
        let state = self.0.clone();
        let hwnd = state.hwnd.get();
        if !state.correct_thread() || hwnd.is_null() || state.pending.replace(true) {
            return;
        }
        // SAFETY: posts a value-only message to the same owning HWND.
        if unsafe { PostMessageW(hwnd, REFRESH, 0, 0) } == 0 {
            state.pending.set(false);
        }
    }
    pub fn arm_click(&self, milliseconds: u32) {
        self.cancel_click();
        let physical = primary_button_down();
        self.0.arm(
            CLICK_TIMER,
            &self.0.click,
            if physical { 16 } else { milliseconds },
        );
        if self.0.click.get() {
            self.0.click_watch.set(Some(ClickWatch {
                deadline: Instant::now() + Duration::from_millis(u64::from(milliseconds)),
                physical,
                restored: false,
            }));
        }
    }
    pub fn cancel_click(&self) {
        self.0.cancel(CLICK_TIMER, &self.0.click);
        self.0.click_watch.set(None);
    }
    pub fn arm_auto_hide(&self, milliseconds: u32) {
        self.0.arm(HIDE_TIMER, &self.0.auto_hide, milliseconds);
    }
    pub fn counting_down(&self) -> bool {
        self.0.auto_hide.get()
    }
    pub fn clear_timers(&self) {
        self.0.clear();
    }
    pub fn resize(&self, width: i32, height: i32) -> bool {
        let state = self.0.clone();
        let hwnd = state.hwnd.get();
        if !state.correct_thread() || hwnd.is_null() || width <= 0 || height <= 0 {
            return false;
        }
        // SAFETY: synchronous window positioning is reentrant; local Rc
        // keeps the state valid and no mutable reference is held.
        (unsafe {
            SetWindowPos(
                hwnd,
                null_mut(),
                0,
                0,
                width,
                height,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOZORDER | SWP_NOREDRAW,
            )
        }) != 0
    }
    pub fn place(&self, x: i32, y: i32, preview: bool) -> bool {
        let state = self.0.clone();
        let hwnd = state.hwnd.get();
        if !state.correct_thread() || hwnd.is_null() {
            return false;
        }
        // SAFETY: HWND and optional z-order constant are valid, no borrowed
        // state survives across synchronous WM_WINDOWPOSCHANGING callbacks.
        (unsafe {
            SetWindowPos(
                hwnd,
                if preview { HWND_TOP } else { HWND_TOPMOST },
                x,
                y,
                0,
                0,
                SWP_NOSIZE
                    | SWP_NOACTIVATE
                    | if preview {
                        SWP_NOOWNERZORDER
                    } else {
                        SWP_NOREDRAW
                    },
            )
        }) != 0
    }
}
impl Drop for PanelHost {
    fn drop(&mut self) {
        self.0.clone().destroy();
    }
}

mod messages;
use messages::window_proc;

/// Preserve the legacy service-side DPI conversion, including a null HWND.
pub fn physical_to_logical_position(
    rect: weasel_core::candidate::layout::Rect,
) -> weasel_core::candidate::layout::Rect {
    use windows_sys::Win32::{
        Foundation::POINT, UI::HiDpi::PhysicalToLogicalPointForPerMonitorDPI,
    };
    let mut lt = POINT {
        x: rect.left,
        y: rect.top,
    };
    let mut rb = POINT {
        x: rect.right,
        y: rect.bottom,
    };
    // SAFETY: writable stack points; Win32 validates the legacy null HWND.
    unsafe {
        PhysicalToLogicalPointForPerMonitorDPI(std::ptr::null_mut(), &mut lt);
        PhysicalToLogicalPointForPerMonitorDPI(std::ptr::null_mut(), &mut rb);
    }
    weasel_core::candidate::layout::Rect {
        left: lt.x,
        top: lt.y,
        right: rb.x,
        bottom: rb.y,
    }
}

#[cfg(test)]
mod click_watch_tests;
