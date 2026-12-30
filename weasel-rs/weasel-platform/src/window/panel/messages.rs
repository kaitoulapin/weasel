//! Window-message dispatch and reentrant HWND lifetime boundary.
use super::*;

pub(super) unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // A Rust panic must never unwind through Win32. Failure is delegated to
    // the default procedure; the NCDESTROY path detaches the HWND reference.
    catch_unwind(AssertUnwindSafe(|| {
        window_proc_inner(hwnd, message, wparam, lparam)
    }))
    .unwrap_or_else(|_| {
        // SAFETY: Win32 supplied the message parameters for its default handler.
        unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
    })
}

fn window_proc_inner(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if message == WM_NCCREATE {
        if lparam == 0 {
            return 0;
        }
        // SAFETY: WM_NCCREATE supplies a CREATESTRUCTW whose lpCreateParams
        // is a borrowed Rc<State> from our synchronous CreateWindowExW.
        let pointer = unsafe {
            (*(lparam as *const CREATESTRUCTW))
                .lpCreateParams
                .cast::<State>()
        };
        if pointer.is_null() {
            return 0;
        }
        // SAFETY: the create caller holds one strong reference. The HWND
        // owns a second one until its NCDESTROY message.
        unsafe {
            SetLastError(0);
            if SetWindowLongPtrW(hwnd, GWLP_USERDATA, pointer as _) == 0 && GetLastError() != 0 {
                return 0;
            }
            Rc::increment_strong_count(pointer);
        }
        // SAFETY: the additional strong reference keeps the state alive.
        unsafe {
            (*pointer).hwnd.set(hwnd);
        }
    }
    // SAFETY: only this procedure writes GWLP_USERDATA. The HWND strong
    // reference is live until NCDESTROY clears the pointer.
    let pointer = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const State;
    if pointer.is_null() {
        // SAFETY: delegate unowned messages to the OS.
        return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
    }
    // SAFETY: retain a separate dispatch reference across reentrant calls.
    let state = unsafe {
        Rc::increment_strong_count(pointer);
        Rc::from_raw(pointer)
    };
    match message {
        WM_NCDESTROY => {
            // Clear the user data before dropping the HWND strong reference.
            // SAFETY: this is the sole detach notification for this HWND.
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Rc::from_raw(pointer));
            }
            if state.hwnd.get() == hwnd {
                state.hwnd.set(null_mut());
                state.pending.set(false);
            }
        }
        WM_DESTROY => {
            state.clear();
            state.reset_drag();
            // SAFETY: the HWND still exists during WM_DESTROY.
            unsafe {
                if GetCapture() == hwnd {
                    ReleaseCapture();
                }
            }
            state.send(Event::Destroy, hwnd, wparam, lparam);
            return 0;
        }
        REFRESH => {
            state.pending.set(false);
            state.send(Event::Refresh, hwnd, wparam, lparam);
            return 0;
        }
        #[cfg(feature = "independent-renderer")]
        WM_DWMCOMPOSITIONCHANGED if state.glass.get().is_some() => {
            state.glass.set(Some(apply_glass(hwnd)));
            state.send(Event::Refresh, hwnd, wparam, lparam);
            return 0;
        }
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as isize,
        WM_PAINT => state.send(Event::Paint, hwnd, wparam, lparam),
        REMOTE_FRAME => {
            state.send(Event::RemoteFrame, hwnd, wparam, lparam);
            return 0;
        }
        WM_MOUSEMOVE => state.send(Event::MouseMove, hwnd, wparam, lparam),
        WM_MOUSEWHEEL => {
            state.send(Event::MouseWheel, hwnd, wparam, lparam);
            return 0;
        }
        WM_LBUTTONUP => {
            state.send(Event::MouseUp, hwnd, wparam, lparam);
            return 0;
        }
        WM_LBUTTONDOWN => {
            state.send(Event::MouseDown, hwnd, wparam, lparam);
            return 0;
        }
        WM_DPICHANGED => {
            state.send(Event::DpiChanged, hwnd, wparam, lparam);
            return 0;
        }
        WM_TIMER if wparam == CLICK_TIMER => {
            if state.click.get()
                && let Some(mut watch) = state.click_watch.get()
            {
                match watch.tick(Instant::now(), primary_button_down()) {
                    ClickTick::Wait => {}
                    ClickTick::Restore => {
                        if watch.physical {
                            state.click_watch.set(Some(watch));
                        } else {
                            state.cancel(CLICK_TIMER, &state.click);
                            state.click_watch.set(None);
                        }
                        state.send(Event::ClickTimer, hwnd, wparam, lparam);
                    }
                    ClickTick::Released => {
                        state.cancel(CLICK_TIMER, &state.click);
                        state.click_watch.set(None);
                        state.send(Event::ClickReleased, hwnd, wparam, lparam);
                    }
                }
            }
            return 0;
        }
        WM_TIMER if wparam == HIDE_TIMER => {
            if state.auto_hide.get() {
                state.cancel(HIDE_TIMER, &state.auto_hide);
                state.send(Event::AutoHideTimer, hwnd, wparam, lparam);
            }
            return 0;
        }
        _ => {}
    }
    // SAFETY: use the standard default procedure (including paint validation).
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}
