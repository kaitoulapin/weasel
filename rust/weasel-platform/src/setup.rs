//! Safe adapters for the C++ registration and elevation library.
// Inline wrappers keep native references at the consumer that links the archive.

unsafe extern "C" {
    fn weasel_setup_is_admin() -> i32;
    fn weasel_setup_elevate(arguments: *const u16) -> i32;
    fn weasel_setup_register(language: u16, installing: i32, clean_legacy: i32) -> i32;
    fn weasel_setup_saved_language() -> u16;
    fn weasel_portable_desktop_state() -> i32;
    fn weasel_portable_start_server(root: *const u16) -> i32;
}

#[inline]
pub fn is_admin() -> i32 {
    // SAFETY: membership query takes no pointers and retains no handles.
    unsafe { weasel_setup_is_admin() }
}

#[inline]
pub fn elevate(arguments: &str) -> i32 {
    let arguments: Vec<u16> = arguments.encode_utf16().chain([0]).collect();
    if arguments[..arguments.len() - 1].contains(&0) {
        return 1;
    }
    // SAFETY: terminated string remains live for this synchronous call.
    unsafe { weasel_setup_elevate(arguments.as_ptr()) }
}

#[inline]
pub fn register(language: u16, installing: bool, clean_legacy: bool) -> i32 {
    // SAFETY: scalar inputs; native code balances COM and catches exceptions.
    unsafe { weasel_setup_register(language, installing.into(), clean_legacy.into()) }
}

#[inline]
pub fn saved_language() -> u16 {
    // SAFETY: read-only native registry query, no caller pointers.
    unsafe { weasel_setup_saved_language() }
}

#[inline]
pub fn desktop_state() -> i32 {
    // SAFETY: native query has no arguments and retains no handles.
    unsafe { weasel_portable_desktop_state() }
}

#[inline]
pub fn start_desktop_server(root: &std::path::Path) -> i32 {
    use std::os::windows::ffi::OsStrExt;
    if !root.is_absolute() {
        return windows_sys::Win32::Foundation::E_INVALIDARG;
    }
    let root: Vec<u16> = root.as_os_str().encode_wide().chain([0]).collect();
    if root[..root.len() - 1].contains(&0) {
        return windows_sys::Win32::Foundation::E_INVALIDARG;
    }
    // SAFETY: live terminated path; native broker rechecks the desktop SID.
    unsafe { weasel_portable_start_server(root.as_ptr()) }
}
