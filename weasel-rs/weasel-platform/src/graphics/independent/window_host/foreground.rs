//! Foreground HWND verification and WinEvent hook ownership.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct FocusTarget {
    pub(super) root: u64,
    focus: u64,
    pid: u32,
}

impl FocusTarget {
    fn checked(root: u64, focus: u64, focus_root: u64, pid: u32) -> Option<Self> {
        (root != 0 && focus != 0 && focus_root == root && pid != 0).then_some(Self {
            root,
            focus,
            pid,
        })
    }

    pub(super) fn pid(self) -> u32 {
        self.pid
    }

    pub(super) fn accepts(self, root: u64, pid: u32) -> bool {
        self.root == root && self.pid == pid
    }
}

#[cfg(test)]
fn fixture_foreground() -> Option<u64> {
    if let Some(value) = crate::graphics::remote::model::fixture_foreground_file() {
        return Some(value);
    }
    static FIXTURE: OnceLock<Option<u64>> = OnceLock::new();
    *FIXTURE.get_or_init(|| {
        std::env::var("WEASEL_TEST_FOREGROUND_WINDOW")
            .ok()
            .and_then(|s| s.parse().ok())
    })
}

fn window_pid(hwnd: HWND) -> u32 {
    let mut pid = 0;
    // SAFETY: HWND is an identity supplied by Windows; pid is writable.
    if !hwnd.is_null() && unsafe { GetWindowThreadProcessId(hwnd, &mut pid) } != 0 {
        pid
    } else {
        0
    }
}

fn target_for_windows(root: HWND, focus: HWND) -> Option<FocusTarget> {
    if root.is_null() || focus.is_null() {
        return None;
    }
    let focus_root = if focus == root {
        root
    } else {
        // SAFETY: HWND is a borrowed OS identity; this query does not dereference caller memory.
        unsafe { GetAncestor(focus, GA_ROOT) }
    };
    FocusTarget::checked(
        root as usize as u64,
        focus as usize as u64,
        focus_root as usize as u64,
        window_pid(focus),
    )
}

/// The foreground frame may belong to ApplicationFrameHost while the actual
/// keyboard focus belongs to a different process (e.g. SystemSettings).
/// Validate the focused child against the foreground window tree, not the
/// process that happens to own its outer frame.
pub(super) fn focus_target() -> Option<FocusTarget> {
    #[cfg(test)]
    if let Some(value) = fixture_foreground() {
        return FocusTarget::checked(value, value, value, window_pid(value as usize as HWND));
    }

    // SAFETY: these are read-only window queries. GUI info is initialized with
    // its required size; all returned HWNDs are borrowed OS identities.
    unsafe {
        let root = GetForegroundWindow();
        if root.is_null() {
            return None;
        }
        let mut info = GUITHREADINFO {
            cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        if GetGUIThreadInfo(0, &mut info) == 0 || info.hwndFocus.is_null() {
            return None;
        }
        let target = target_for_windows(root, info.hwndFocus)?;
        (GetForegroundWindow() == root).then_some(target)
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cross_process_focus_uses_child_pid_and_requires_same_root() {
        // The shell owns HWND 10, but PID 42 owns its keyboard-focused child.
        let target = FocusTarget::checked(10, 20, 10, 42).unwrap();
        assert_eq!(target.root, 10);
        assert!(target.accepts(10, 42));
        assert!(!target.accepts(10, 99)); // frame host cannot impersonate the child
        assert!(!target.accepts(11, 42));
        assert!(FocusTarget::checked(10, 20, 11, 42).is_none());
        assert_ne!(Some(target), FocusTarget::checked(10, 21, 10, 42));
        assert_ne!(Some(target), FocusTarget::checked(10, 20, 10, 43));
    }

    #[test]
    fn ordinary_focus_and_invalid_os_samples() {
        assert!(FocusTarget::checked(10, 10, 10, 42).is_some());
        for (root, focus, focus_root, pid) in [
            (0, 20, 10, 42),
            (10, 0, 10, 42),
            (10, 20, 0, 42),
            (10, 20, 10, 0),
        ] {
            assert!(FocusTarget::checked(root, focus, focus_root, pid).is_none());
        }
    }
}

mod popup;
pub(super) use popup::{PopupWatch, clear_popup_pending, host_popup_occludes};

#[cfg(test)]
mod hosted_focus_test;
