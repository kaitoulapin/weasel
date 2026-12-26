//! Scoped foreign effects for the Rust-owned service window. No native
//! pointer is retained beyond the owner-thread window's lifetime.
use crate::{
    runtime::Runtime,
    service_window::{Effects, ServiceHost},
};
use std::{
    ffi::c_void,
    panic::{AssertUnwindSafe, catch_unwind},
    ptr, slice,
};
use weasel_platform::{system::theme::Palette, window::owned::OwnedWindow};
use windows_sys::Win32::Foundation::{ERROR_GEN_FAILURE, ERROR_INVALID_PARAMETER};

#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct WindowCallbacks {
    created: unsafe extern "C" fn(*mut c_void, isize, *const PaletteView) -> i32,
    destroyed: unsafe extern "C" fn(*mut c_void),
    closed: unsafe extern "C" fn(*mut c_void),
    end_session: unsafe extern "C" fn(*mut c_void),
    refresh_theme: unsafe extern "C" fn(*mut c_void, *const PaletteView) -> i32,
    command: unsafe extern "C" fn(*mut c_void, usize, isize) -> i32,
    refresh_tray: unsafe extern "C" fn(*mut c_void),
}
#[repr(C)]
struct PaletteView {
    colors: Palette,
}

#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct WindowOptions {
    notify: u32,
    ascii_enable: u32,
    ascii_disable: u32,
}
pub(crate) struct NativeEffects {
    runtime: *const Runtime,
    context: *mut c_void,
    callbacks: WindowCallbacks,
}

impl NativeEffects {
    fn runtime(&self) -> &Runtime {
        // SAFETY: caller owns the stable Runtime until the window is dropped.
        unsafe { &*self.runtime }
    }
}

impl Effects for NativeEffects {
    fn created(&self, hwnd: isize, colors: Palette) -> bool {
        let palette = PaletteView { colors };
        // SAFETY: callback context is retained by the native owner; palette is borrowed only for this call.
        unsafe { (self.callbacks.created)(self.context, hwnd, &palette) != 0 }
    }
    fn destroyed(&self) {
        // SAFETY: callback context is retained through synchronous teardown.
        unsafe { (self.callbacks.destroyed)(self.context) }
    }
    fn closed(&self) {
        // SAFETY: callback clears the native borrowed HWND before owner drop.
        unsafe { (self.callbacks.closed)(self.context) }
    }
    fn end_session(&self) {
        // SAFETY: callback joins the listener before finalizing native effects.
        unsafe { (self.callbacks.end_session)(self.context) }
    }
    fn try_effect<T>(&self, run: impl FnOnce() -> T) -> Option<T> {
        self.runtime().dispatcher().try_run(run)
    }
    fn refresh_theme(&self, colors: Palette) -> bool {
        let palette = PaletteView { colors };
        // SAFETY: dispatch gate excludes native engine effects on the worker.
        unsafe { (self.callbacks.refresh_theme)(self.context, &palette) };
        true
    }
    fn command(&self, wparam: usize, lparam: isize) -> bool {
        // SAFETY: callback is synchronous; ASCII commands are gated by
        // ServiceHost, other commands only enqueue desktop work.
        unsafe { (self.callbacks.command)(self.context, wparam, lparam) != 0 }
    }
    fn refresh_tray(&self) {
        // SAFETY: synchronous mailbox notification, outside the dispatch gate.
        unsafe { (self.callbacks.refresh_tray)(self.context) }
    }
}

type Window = OwnedWindow<ServiceHost<NativeEffects>>;

/// # Safety
/// The class and callbacks are valid for this call. The context and runtime
/// must remain live until the returned window is freed on its owner thread.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn weasel_server_window_create(
    runtime: *const Runtime,
    context: *mut c_void,
    class: *const u16,
    len: usize,
    callbacks: *const WindowCallbacks,
    options: WindowOptions,
    error: *mut u32,
) -> *mut Window {
    if error.is_null() {
        return ptr::null_mut();
    }
    let result = catch_unwind(AssertUnwindSafe(|| -> std::io::Result<Window> {
        if runtime.is_null()
            || context.is_null()
            || class.is_null()
            || len > isize::MAX as usize / 2
            || callbacks.is_null()
            || options.notify == u32::MAX
        {
            return Err(std::io::Error::from_raw_os_error(
                ERROR_INVALID_PARAMETER as i32,
            ));
        }
        // SAFETY: the caller retains both input views for this call.
        let class = String::from_utf16(unsafe { slice::from_raw_parts(class, len) })
            .map_err(|_| std::io::ErrorKind::InvalidInput)?;
        // SAFETY: callback table is copied; the native context outlives Window.
        let callbacks = unsafe { *callbacks };
        let effects = NativeEffects {
            runtime,
            context,
            callbacks,
        };
        ServiceHost::create(
            &class,
            options.notify,
            [options.ascii_enable, options.ascii_disable],
            effects,
        )
    }));
    let (window, code) = match result {
        Ok(Ok(window)) => (Box::into_raw(Box::new(window)), 0),
        Ok(Err(error)) => (
            ptr::null_mut(),
            error
                .raw_os_error()
                .map_or(ERROR_GEN_FAILURE, |code| code as u32),
        ),
        Err(_) => (ptr::null_mut(), ERROR_GEN_FAILURE),
    };
    // SAFETY: caller supplies writable error storage.
    unsafe { *error = code };
    window
}

/// # Safety
/// Called exactly once on the creating thread, with the native context and
/// Runtime still alive. Destruction may synchronously dispatch messages.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn weasel_server_window_free(window: *mut Window) {
    if !window.is_null() {
        // SAFETY: allocation came from Box::into_raw and ownership is returned.
        drop(unsafe { Box::from_raw(window) });
    }
}
