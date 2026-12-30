#[cfg(any(
    feature = "desktop-picker",
    all(
        feature = "graphics",
        any(not(test), feature = "preview", feature = "independent-renderer")
    )
))]
pub(crate) mod dpi;
#[cfg(all(
    feature = "native-bridge",
    any(not(test), feature = "preview", feature = "independent-renderer")
))]
pub(crate) mod tip_panel;

#[cfg(all(feature = "graphics", any(not(test), feature = "preview")))]
pub mod notice;
#[cfg(all(
    feature = "graphics",
    any(not(test), feature = "preview", feature = "independent-renderer")
))]
#[allow(
    unsafe_code,
    reason = "Win32 candidate window ownership and CXX callback boundary"
)]
pub mod panel;
#[cfg(feature = "desktop-picker")]
#[allow(unsafe_code, reason = "Win32 GDI snapshot and picker message handling")]
pub mod picker;
#[cfg(feature = "preview")]
#[allow(unsafe_code, reason = "Win32 preview window and graphics ownership")]
pub mod preview;

#[cfg(feature = "owned-window")]
pub mod owned;

use std::{
    os::windows::io::{AsRawHandle, OwnedHandle},
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::WAIT_OBJECT_0,
    System::Threading::{INFINITE, WaitForSingleObject},
    UI::WindowsAndMessaging::{
        DispatchMessageW, GetMessageW, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx,
        PM_NOREMOVE, PM_QS_SENDMESSAGE, PeekMessageW, PostQuitMessage, QS_SENDMESSAGE,
        TranslateMessage,
    },
};

/// Query a borrowed HWND without owning or mutating it.
#[cfg(any(feature = "preview", feature = "graphics-base"))]
pub(crate) fn is_current_thread_window(window: isize) -> bool {
    use windows_sys::Win32::{
        System::Threading::GetCurrentThreadId, UI::WindowsAndMessaging::GetWindowThreadProcessId,
    };
    // SAFETY: read-only OS queries validate the numeric HWND.
    window != 0
        && unsafe {
            GetWindowThreadProcessId(window as _, std::ptr::null_mut()) == GetCurrentThreadId()
        }
}

pub fn wait_with_sent_messages(thread: &OwnedHandle) {
    let handle = thread.as_raw_handle();
    loop {
        // SAFETY: the independently owned thread handle and its array stay live during wait.
        let result = unsafe {
            MsgWaitForMultipleObjectsEx(1, &handle, INFINITE, QS_SENDMESSAGE, MWMO_INPUTAVAILABLE)
        };
        if result == WAIT_OBJECT_0 {
            return;
        }
        let mut message = MSG::default();
        // SAFETY: MSG is writable; this services synchronous sent messages
        // on the caller's thread only, leaving posted commands queued.
        unsafe {
            PeekMessageW(
                &mut message,
                null_mut(),
                0,
                0,
                PM_NOREMOVE | PM_QS_SENDMESSAGE,
            )
        };
        if result != WAIT_OBJECT_0 + 1 {
            // Unexpected wait failure must not let a native context outlive
            // its owner or force a blocking join while a worker sends a message.
            // SAFETY: bounded wait on the same live thread handle.
            if unsafe { WaitForSingleObject(handle, 10) } == WAIT_OBJECT_0 {
                return;
            }
        }
    }
}

/// Own the caller's message queue. Dispatch queued and sent Windows messages
/// on their originating thread before running the safe application callback.
pub fn run_message_loop(mut after_dispatch: impl FnMut()) -> std::io::Result<i32> {
    let mut message = MSG::default();
    loop {
        // SAFETY: MSG is writable and the null HWND selects the current thread.
        let result = unsafe { GetMessageW(&mut message, null_mut(), 0, 0) };
        match result {
            -1 => return Err(std::io::Error::last_os_error()),
            0 => return Ok(message.wParam as i32),
            _ => {
                // SAFETY: GetMessageW initialized the message on this thread.
                unsafe {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
                after_dispatch();
            }
        }
    }
}

pub fn quit_message_loop() {
    // SAFETY: posts to the calling thread, with a fixed success exit code.
    unsafe { PostQuitMessage(0) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::{
        System::Threading::GetCurrentThreadId,
        UI::WindowsAndMessaging::{PostThreadMessageW, WM_NULL},
    };

    #[test]
    fn real_message_loop_dispatches_and_preserves_quit_code() {
        std::thread::spawn(|| {
            let mut message = MSG::default();
            // SAFETY: create this test thread's own queue; no foreign windows.
            unsafe {
                PeekMessageW(&mut message, null_mut(), 0, 0, PM_NOREMOVE);
                assert_ne!(PostThreadMessageW(GetCurrentThreadId(), WM_NULL, 0, 0), 0);
                PostQuitMessage(17);
            }
            let mut dispatched = 0;
            assert_eq!(run_message_loop(|| dispatched += 1).unwrap(), 17);
            assert_eq!(dispatched, 1);
        })
        .join()
        .unwrap();
    }
}
