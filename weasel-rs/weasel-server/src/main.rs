#![cfg_attr(windows, no_main)]
#![cfg_attr(windows, windows_subsystem = "windows")]
/// Windows GUI entry point.
///
/// # Safety
/// Called by the Windows CRT with a valid NUL-terminated command tail.
#[cfg(windows)]
#[allow(unsafe_code, reason = "Windows CRT entry boundary")]
#[unsafe(no_mangle)]
pub unsafe extern "system" fn wWinMain(
    instance: isize,
    previous: isize,
    tail: *const u16,
    show: i32,
) -> i32 {
    // SAFETY: Windows CRT supplies the exact valid command tail for this call.
    unsafe { weasel_server::run_command_tail(instance, previous, tail, show) }
}
#[cfg(not(windows))]
fn main() {}
