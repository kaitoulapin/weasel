//! Foreground HWND verification and WinEvent hook ownership.
use super::*;

pub(super) fn foreground_window() -> u64 {
    #[cfg(test)]
    {
        if let Some(value) = crate::graphics::remote::model::fixture_foreground_file() {
            return value;
        }
        static FIXTURE: OnceLock<Option<u64>> = OnceLock::new();
        if let Some(value) = *FIXTURE.get_or_init(|| {
            std::env::var("WEASEL_TEST_FOREGROUND_WINDOW")
                .ok()
                .and_then(|s| s.parse().ok())
        }) {
            return value;
        }
    }
    // SAFETY: read-only OS query, numeric identity is compared, never dereferenced.
    unsafe { GetForegroundWindow() as usize as u64 }
}
pub(super) fn foreground_pid() -> u32 {
    let mut pid = 0;
    // SAFETY: OS supplies a borrowed HWND, and pid is a writable scalar.
    unsafe {
        let hwnd = foreground_window() as usize as HWND;
        if !hwnd.is_null() {
            GetWindowThreadProcessId(hwnd, &mut pid);
        }
    }
    pid
}
pub(super) struct ForegroundHook(pub(super) HWINEVENTHOOK);
impl Drop for ForegroundHook {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: hook handle was acquired on this thread and is released once.
            unsafe {
                UnhookWinEvent(self.0);
            }
        }
    }
}
pub(super) unsafe extern "system" fn foreground_event(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    // SAFETY: OUTOFCONTEXT is delivered on the installing thread; the message carries no pointer.
    unsafe {
        PostThreadMessageW(GetCurrentThreadId(), FOCUS, 0, 0);
    }
}
