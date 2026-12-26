//! Thread-local HWND ownership for custom Win32 message handlers.
//! The thread owns a strong reference until WM_NCDESTROY. Rust callers never
//! transfer a mutable borrow into a potentially reentrant window procedure.
use std::{
    any::Any,
    cell::{Cell, RefCell},
    collections::HashMap,
    io,
    panic::{AssertUnwindSafe, catch_unwind},
    ptr::{null, null_mut},
    rc::Rc,
};
use windows_sys::Win32::{
    Foundation::{ERROR_CLASS_ALREADY_EXISTS, HWND, LPARAM, LRESULT, WPARAM},
    Graphics::Gdi::{COLOR_WINDOW, UpdateWindow},
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Input::KeyboardAndMouse::SetFocus,
        WindowsAndMessaging::{
            CREATESTRUCTW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
            GetClassInfoW, GetForegroundWindow, GetMessageW, HCURSOR, KillTimer, LoadCursorW, MSG,
            PostMessageW, PostQuitMessage, RegisterClassW, SW_SHOW, SetForegroundWindow, SetTimer,
            ShowWindow, TranslateMessage, WM_NCCREATE, WM_NCDESTROY, WNDCLASSW,
        },
    },
};

thread_local! {
    static PENDING: RefCell<Option<Rc<dyn Any>>> = const { RefCell::new(None) };
    static LIVE: RefCell<HashMap<isize, Rc<dyn Any>>> = RefCell::new(HashMap::new());
}

// Nested CreateWindowExW calls may temporarily replace an outer pending
// window. Restore the previous owner even during unwinding.
struct Pending(Option<Rc<dyn Any>>);
impl Pending {
    fn new(context: Rc<dyn Any>) -> Self {
        Self(PENDING.with(|slot| slot.replace(Some(context))))
    }
}
impl Drop for Pending {
    fn drop(&mut self) {
        PENDING.with(|slot| {
            slot.replace(self.0.take());
        });
    }
}

pub enum Cursor {
    Arrow,
    Crosshair,
}

pub enum Background {
    None,
    SystemWindow,
}

pub struct WindowSpec<'a> {
    pub class: &'a str,
    pub title: Option<&'a str>,
    pub class_style: u32,
    pub background: Background,
    pub cursor: Cursor,
    pub ex_style: u32,
    pub style: u32,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

pub trait Handler: Sized {
    /// Called after the HWND is detached, before default NCDESTROY processing.
    fn closed(&self) {}

    fn message(
        &self,
        window: &Context<Self>,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> Option<LRESULT>;
}

pub struct Context<H> {
    handler: H,
    hwnd: Cell<HWND>,
    closing: Cell<bool>,
}

impl<H> Context<H> {
    pub fn hwnd(&self) -> HWND {
        self.hwnd.get()
    }
    pub fn closing(&self) -> bool {
        self.closing.get()
    }

    pub fn post(&self, message: u32, wparam: WPARAM, lparam: LPARAM) -> bool {
        let hwnd = self.hwnd();
        // SAFETY: only posts numeric message values to this live window.
        !hwnd.is_null() && unsafe { PostMessageW(hwnd, message, wparam, lparam) } != 0
    }

    pub fn set_timer(&self, id: usize, delay_ms: u32) -> bool {
        let hwnd = self.hwnd();
        // SAFETY: the creating thread owns the window; no raw callback.
        !hwnd.is_null() && unsafe { SetTimer(hwnd, id, delay_ms, None) } != 0
    }

    pub fn kill_timer(&self, id: usize) {
        let hwnd = self.hwnd();
        if !hwnd.is_null() {
            // SAFETY: timer belongs to this window.
            unsafe { KillTimer(hwnd, id) };
        }
    }

    pub fn close(&self) {
        let hwnd = self.hwnd();
        if hwnd.is_null() || self.closing.replace(true) {
            return;
        }
        // SAFETY: the creating thread owns this live window; NCDESTROY clears
        // the handle and registry entry synchronously. Rc keeps the state alive.
        if unsafe { DestroyWindow(hwnd) } == 0 {
            self.closing.set(false);
        }
    }
}

pub struct OwnedWindow<H>(Rc<Context<H>>);

impl<H: Handler + 'static> OwnedWindow<H> {
    pub fn create(spec: WindowSpec<'_>, handler: H) -> io::Result<Self> {
        if spec.class.is_empty()
            || spec.class.contains('\0')
            || spec.title.is_some_and(|title| title.contains('\0'))
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let class: Vec<u16> = spec.class.encode_utf16().chain([0]).collect();
        let title = spec
            .title
            .map(|value| value.encode_utf16().chain([0]).collect::<Vec<_>>());
        // SAFETY: null requests the process image module, valid for this process.
        let module = unsafe { GetModuleHandleW(null()) };
        if module.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the cursor is a system-owned resource, not a caller pointer.
        let cursor: HCURSOR = unsafe {
            LoadCursorW(
                null_mut(),
                match spec.cursor {
                    Cursor::Arrow => windows_sys::Win32::UI::WindowsAndMessaging::IDC_ARROW,
                    Cursor::Crosshair => windows_sys::Win32::UI::WindowsAndMessaging::IDC_CROSS,
                },
            )
        };
        let wc = WNDCLASSW {
            style: spec.class_style,
            hbrBackground: match spec.background {
                Background::None => null_mut(),
                // Win32 encodes system color brushes as COLOR_* + 1.
                Background::SystemWindow => (COLOR_WINDOW as usize + 1) as _,
            },
            hInstance: module,
            lpfnWndProc: Some(window_proc::<H>),
            hCursor: cursor,
            lpszClassName: class.as_ptr(),
            ..Default::default()
        };
        // SAFETY: the window class is initialized and the name is terminated.
        if unsafe { RegisterClassW(&wc) } == 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(ERROR_CLASS_ALREADY_EXISTS.cast_signed()) {
                return Err(error);
            }
            let mut existing = WNDCLASSW::default();
            // SAFETY: the class name and module remain live; output is writable.
            let found = unsafe { GetClassInfoW(module, class.as_ptr(), &mut existing) } != 0;
            if !found
                || !existing
                    .lpfnWndProc
                    .zip(wc.lpfnWndProc)
                    .is_some_and(|(a, b)| std::ptr::fn_addr_eq(a, b))
            {
                return Err(error);
            }
        }
        let context = Rc::new(Context {
            handler,
            hwnd: Cell::new(null_mut()),
            closing: Cell::new(false),
        });
        let _pending = Pending::new(context.clone());
        // SAFETY: pending owns the context for the synchronous create; its
        // pointer is merely an identity token. NCDESTROY removes the Rc.
        let hwnd = unsafe {
            CreateWindowExW(
                spec.ex_style,
                class.as_ptr(),
                title.as_ref().map_or(null(), |value| value.as_ptr()),
                spec.style,
                spec.x,
                spec.y,
                spec.width,
                spec.height,
                null_mut(),
                null_mut(),
                module,
                Rc::as_ptr(&context).cast(),
            )
        };
        if hwnd.is_null() {
            let error = io::Error::last_os_error();
            context.close();
            return Err(error);
        }
        Ok(Self(context))
    }

    pub fn context(&self) -> &Context<H> {
        &self.0
    }
    #[cfg(test)]
    pub fn weak_context(&self) -> std::rc::Weak<Context<H>> {
        Rc::downgrade(&self.0)
    }
    pub fn handler(&self) -> &H {
        &self.0.handler
    }

    pub fn show_foreground(&self) -> io::Result<()> {
        let hwnd = self.0.hwnd();
        if hwnd.is_null() {
            return Err(io::Error::other("window has closed"));
        }
        // SAFETY: the window belongs to this message thread. All calls may
        // synchronously dispatch messages; no mutable Rust borrow is held.
        unsafe {
            ShowWindow(hwnd, SW_SHOW);
            if self.0.hwnd() != hwnd {
                return Err(io::Error::other("window closed during activation"));
            }
            SetForegroundWindow(hwnd);
            if self.0.hwnd() != hwnd || GetForegroundWindow() != hwnd {
                return Err(io::Error::other("window did not receive foreground focus"));
            }
            SetFocus(hwnd);
            if self.0.hwnd() == hwnd {
                UpdateWindow(hwnd);
            }
        }
        Ok(())
    }

    /// Run this window's modal loop without consuming the outer loop's quit.
    pub fn run_nested(&self) -> io::Result<bool> {
        let mut message = MSG::default();
        while !self.0.hwnd().is_null() {
            // SAFETY: the thread's queue and initialized message storage are valid.
            match unsafe { GetMessageW(&mut message, null_mut(), 0, 0) } {
                -1 => return Err(io::Error::last_os_error()),
                0 => {
                    // SAFETY: propagate WM_QUIT to the caller's outer loop.
                    unsafe { PostQuitMessage(message.wParam as i32) };
                    return Ok(false);
                }
                _ => {
                    // SAFETY: GetMessageW initialized this message on its owning thread.
                    unsafe {
                        TranslateMessage(&message);
                        DispatchMessageW(&message);
                    }
                }
            }
        }
        Ok(true)
    }
}

impl<H> Drop for OwnedWindow<H> {
    fn drop(&mut self) {
        self.0.close();
    }
}

fn find<H: Handler + 'static>(hwnd: HWND) -> Option<Rc<Context<H>>> {
    LIVE.try_with(|windows| windows.borrow().get(&(hwnd as isize)).cloned())
        .ok()
        .flatten()?
        .downcast()
        .ok()
}

fn detach<H: Handler + 'static>(hwnd: HWND) {
    let context = LIVE
        .try_with(|windows| windows.borrow_mut().remove(&(hwnd as isize)))
        .ok()
        .flatten()
        .and_then(|context| context.downcast::<Context<H>>().ok());
    if let Some(context) = context {
        context.hwnd.set(null_mut());
        let _ = catch_unwind(AssertUnwindSafe(|| context.handler.closed()));
    }
}

unsafe extern "system" fn window_proc<H: Handler + 'static>(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_NCCREATE {
        let context = PENDING
            .try_with(|slot| slot.borrow().as_ref().cloned())
            .ok()
            .flatten()
            .and_then(|context| context.downcast::<Context<H>>().ok());
        let Some(context) = context else {
            return 0;
        };
        if lparam == 0 || !context.hwnd().is_null() {
            return 0;
        }
        // SAFETY: WM_NCCREATE supplies CREATESTRUCTW for this class.
        // The creation pointer is used only as an identity, never dereferenced.
        let create = unsafe { &*(lparam as *const CREATESTRUCTW) };
        if create.lpCreateParams.cast_const() != Rc::as_ptr(&context).cast() {
            return 0;
        }
        let inserted = LIVE
            .try_with(|windows| {
                use std::collections::hash_map::Entry;
                if let Entry::Vacant(entry) = windows.borrow_mut().entry(hwnd as isize) {
                    entry.insert(context.clone());
                    true
                } else {
                    false
                }
            })
            .unwrap_or(false);
        if !inserted {
            return 0;
        }
        context.hwnd.set(hwnd);
        // SAFETY: default processing receives the original system message.
        let result = unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
        if result == 0 {
            detach::<H>(hwnd);
        }
        return result;
    }

    if message == WM_NCDESTROY {
        // Clear ownership before default processing. Any reentrant dispatch
        // already holds its own Rc, so it cannot observe freed state.
        detach::<H>(hwnd);
    } else if let Some(context) = find::<H>(hwnd) {
        // No map borrow survives the native callback, including nested close.
        match catch_unwind(AssertUnwindSafe(|| {
            context.handler.message(&context, message, wparam, lparam)
        })) {
            Ok(Some(result)) => return result,
            Ok(None) => {}
            Err(_) => {
                context.close();
                return 0;
            }
        }
    }
    // SAFETY: forward messages not handled by the Rust callback unchanged.
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}
