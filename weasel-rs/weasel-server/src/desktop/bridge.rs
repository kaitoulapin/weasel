use super::host;

/// Windows CRT entry point. The raw tail is the CRT's original NUL-terminated
/// WinMain command line, not a reconstructed argument list.
///
/// # Safety
/// Invoked by wWinMainCRTStartup with the documented WinMain ABI.
#[allow(unsafe_code, reason = "Windows CRT entry ABI")]
pub unsafe extern "system" fn run_command_tail(
    _instance: isize,
    _previous: isize,
    tail: *const u16,
    _show: i32,
) -> i32 {
    let result = std::panic::catch_unwind(|| {
        let mut length = 0;
        if !tail.is_null() {
            // SAFETY: the CRT supplies a readable, NUL-terminated command tail.
            while unsafe { *tail.add(length) } != 0 {
                length += 1;
            }
        }
        let command_line = if tail.is_null() {
            &[]
        } else {
            // SAFETY: scanned the entire readable range above.
            unsafe { std::slice::from_raw_parts(tail, length) }
        };
        host::run(command_line)
    });
    match result {
        Ok(Ok(code)) => code,
        Ok(Err(error)) => {
            weasel_platform::desktop::log(&error.to_string());
            -1
        }
        Err(_) => {
            weasel_platform::desktop::log("server panicked");
            -1
        }
    }
}
