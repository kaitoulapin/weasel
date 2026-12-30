//! Class registration and scoped DPI context.
use super::*;

pub(super) const CLASS: windows::core::PCWSTR = windows::core::w!("WeaselPanel");
static CLASS_USERS: Mutex<usize> = Mutex::new(0);

pub(super) struct ClassLease(pub(super) HINSTANCE);
impl ClassLease {
    pub(super) fn acquire() -> Option<Self> {
        let mut module = null_mut();
        // SAFETY: the address belongs to the current module (DLL or EXE)
        // and UNCHANGED_REFCOUNT does not add a module ownership reference.
        let found = unsafe {
            GetModuleHandleExW(
                GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS
                    | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                window_proc as *const () as *const u16,
                &mut module,
            )
        };
        if found == 0 || module.is_null() {
            return None;
        }
        let mut count = CLASS_USERS.lock().unwrap_or_else(|e| e.into_inner());
        if *count == 0 {
            // SAFETY: the cursor is borrowed from the system; the class name
            // and callback live for this module. RegisterClass does not dispatch.
            let cursor = unsafe { LoadCursorW(null_mut(), IDC_ARROW) };
            let class = WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: module,
                hCursor: cursor,
                lpszClassName: CLASS.as_ptr(),
                ..Default::default()
            };
            // SAFETY: initialized WNDCLASSW, module and terminated static name.
            if unsafe { RegisterClassW(&class) } == 0 {
                let mut existing = WNDCLASSW::default();
                // SAFETY: current thread error and writable class info.
                let same = unsafe {
                    GetLastError() == ERROR_CLASS_ALREADY_EXISTS
                        && GetClassInfoW(module, CLASS.as_ptr(), &mut existing) != 0
                } && existing.lpfnWndProc.is_some_and(|proc| {
                    std::ptr::fn_addr_eq(
                        proc,
                        window_proc
                            as unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
                    )
                });
                if !same {
                    return None;
                }
            }
        }
        *count += 1;
        Some(Self(module))
    }
}
impl Drop for ClassLease {
    fn drop(&mut self) {
        let mut count = CLASS_USERS.lock().unwrap_or_else(|e| e.into_inner());
        *count -= 1;
        if *count == 0 {
            // SAFETY: the state stays alive until NCDESTROY; no live panel of
            // this module holds a lease when the counter reaches zero.
            unsafe {
                UnregisterClassW(CLASS.as_ptr(), self.0);
            }
        }
    }
}

pub(crate) struct DpiScope(DPI_AWARENESS_CONTEXT);
impl DpiScope {
    pub(crate) fn new() -> Self {
        // SAFETY: supported Windows targets provide per-monitor v2; prior
        // context is saved and restored only when the call succeeded.
        Self(unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) })
    }
}
impl Drop for DpiScope {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: context was returned by the same thread's API call.
            unsafe {
                SetThreadDpiAwarenessContext(self.0);
            }
        }
    }
}
