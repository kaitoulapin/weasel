//! Recover from an owned topmost popup raised by the active input host.
//! Never attach input queues, poll globally, or activate the candidate HWND.
use super::*;
use std::cell::Cell;
use windows_sys::Win32::Foundation::RECT;

thread_local! {
    static POPUP_PENDING: Cell<bool> = const { Cell::new(false) };
}

pub(in super::super) fn clear_popup_pending() {
    POPUP_PENDING.set(false);
}

pub(in super::super) struct PopupWatch {
    pub(in super::super) pid: u32,
    _hook: ForegroundHook,
}

impl PopupWatch {
    pub(in super::super) fn new(pid: u32) -> Option<Self> {
        // SAFETY: callbacks run on this STA; the hook is scoped to the
        // authenticated foreground client and released when the frame hides.
        let hook = ForegroundHook(unsafe {
            SetWinEventHook(
                EVENT_OBJECT_SHOW,
                EVENT_OBJECT_REORDER,
                std::ptr::null_mut(),
                Some(popup_event),
                pid,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            )
        });
        (!hook.0.is_null()).then_some(Self { pid, _hook: hook })
    }
}

unsafe extern "system" fn popup_event(
    _: HWINEVENTHOOK,
    _: u32,
    hwnd: HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    // Only top-level window notifications, not accessibility child changes.
    if hwnd.is_null() || child != 0 || object != OBJID_WINDOW {
        return;
    }
    // SAFETY: HWND is a borrowed identity from WinEvent.
    if unsafe { GetAncestor(hwnd, GA_ROOT) } != hwnd {
        return;
    }
    if !POPUP_PENDING.replace(true) {
        // SAFETY: OUTOFCONTEXT delivers on the installing message-pump thread.
        if unsafe { PostThreadMessageW(GetCurrentThreadId(), POPUP, 0, 0) } == 0 {
            POPUP_PENDING.set(false);
        }
    }
}

/// A foreground dialog may itself have an owner; match the exact active
/// root in the chain rather than the application's ultimate root owner.
fn belongs_to_root(hwnd: HWND, root: HWND) -> bool {
    let mut owner = hwnd;
    for _ in 0..32 {
        // SAFETY: a bounded walk over borrowed HWND identities.
        owner = unsafe { GetWindow(owner, GW_OWNER) };
        if owner.is_null() {
            return false;
        }
        if owner == root {
            return true;
        }
    }
    false
}

fn intersects(a: RECT, b: RECT) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

pub(in super::super) fn host_popup_occludes(panel: isize, target: FocusTarget) -> bool {
    let panel = panel as HWND;
    let root = target.root as usize as HWND;
    let mut bounds = RECT::default();
    // SAFETY: read-only window identity, geometry and stacking-order queries.
    // HWNDs are borrowed from the OS and never dereferenced.
    unsafe {
        if panel.is_null() || IsWindowVisible(panel) == 0 || GetWindowRect(panel, &mut bounds) == 0
        {
            return false;
        }
        let mut hwnd = GetWindow(panel, GW_HWNDPREV);
        let mut host_blocker = false;
        // The list can change during enumeration. Bound the walk and fail
        // closed; never raise past an overlapping unrelated topmost window.
        for _ in 0..256 {
            if hwnd.is_null() {
                return host_blocker;
            }
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            if style & WS_EX_TOPMOST != 0 && IsWindowVisible(hwnd) != 0 {
                let mut rect = RECT::default();
                if GetWindowRect(hwnd, &mut rect) != 0 && intersects(bounds, rect) {
                    if hwnd == root
                        || window_pid(hwnd) != target.pid
                        || !belongs_to_root(hwnd, root)
                    {
                        return false;
                    }
                    host_blocker = true;
                }
            }
            hwnd = GetWindow(hwnd, GW_HWNDPREV);
        }
        false
    }
}

#[cfg(test)]
mod tests;
