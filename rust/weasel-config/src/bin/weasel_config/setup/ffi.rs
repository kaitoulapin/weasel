//! Safe adapters for the C++ registration and elevation library.

unsafe extern "C" {
    fn weasel_setup_is_admin() -> i32;
    fn weasel_setup_elevate(arguments: *const u16) -> i32;
    fn weasel_setup_register(language: u16, installing: i32, clean_legacy: i32) -> i32;
    fn weasel_setup_saved_language() -> u16;
}

pub(crate) fn is_admin() -> i32 {
    // SAFETY: membership query takes no pointers and retains no handles.
    unsafe { weasel_setup_is_admin() }
}

pub(super) fn elevate(arguments: &str) -> i32 {
    let arguments: Vec<u16> = arguments.encode_utf16().chain([0]).collect();
    // SAFETY: terminated string remains live for this synchronous call.
    unsafe { weasel_setup_elevate(arguments.as_ptr()) }
}

pub(super) fn register(language: u16, installing: bool, clean_legacy: bool) -> i32 {
    // SAFETY: scalar inputs; native code balances COM and catches exceptions.
    unsafe { weasel_setup_register(language, installing.into(), clean_legacy.into()) }
}

pub(super) fn saved_language() -> u16 {
    // SAFETY: read-only native registry query, no caller pointers.
    unsafe { weasel_setup_saved_language() }
}
