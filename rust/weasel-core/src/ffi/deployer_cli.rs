use std::ffi::{c_char, c_int};

use crate::deployer::cli::{self, Action};

// The Windows CRT provides argc readable pointers to NUL-terminated UTF-16
// arguments. Only option tokens are inspected; paths and dictionary names
// stay in their original UTF-16 storage for the synchronous native adapters.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_deployer_parse_cli(argc: usize, argv: *const *const u16) -> Action {
    if argc == 0 || argv.is_null() {
        return Action::Configure;
    }

    cli::parse(argc, |index, token| {
        // SAFETY: parse never accesses an index outside argc, and the host
        // keeps every argument pointer valid while this call is running.
        let arg = unsafe { *argv.add(index) };
        if arg.is_null() {
            return false;
        }
        for (offset, expected) in token.bytes().enumerate() {
            // SAFETY: each earlier code unit matched non-NUL ASCII, so the
            // offset cannot be past the NUL terminator.
            let actual = unsafe { *arg.add(offset) };
            let Ok(actual) = u8::try_from(actual) else {
                return false;
            };
            if !actual.eq_ignore_ascii_case(&expected) {
                return false;
            }
        }
        // SAFETY: all token bytes matched before checking the next code unit.
        unsafe { *arg.add(token.len()) == 0 }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn weasel_deployer_help_text(kind: c_int) -> *const c_char {
    cli::help_text(kind).as_ptr()
}
