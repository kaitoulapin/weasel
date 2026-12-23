use std::{
    os::windows::io::{AsRawHandle, OwnedHandle},
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::WAIT_OBJECT_0,
    System::Threading::{INFINITE, WaitForSingleObject},
    UI::WindowsAndMessaging::{
        MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_NOREMOVE, PM_QS_SENDMESSAGE,
        PeekMessageW, QS_SENDMESSAGE,
    },
};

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
