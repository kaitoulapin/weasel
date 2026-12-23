//! Native UI option read and independent parity-test engine operations.
use rime_api::SessionId;
use std::ffi::{CStr, c_char, c_int};

use super::NativeEngine;

// Each call borrows the engine synchronously. Production requests are
// serialized and dispatched by Rust; independent owners are test-only.
/// # Safety
/// Non-null handle and any string argument must be valid for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_option(
    engine: *const NativeEngine,
    id: SessionId,
    name: *const c_char,
) -> c_int {
    if name.is_null() {
        return 0;
    }
    // SAFETY: native name is a NUL-terminated string valid for this call.
    let name = unsafe { CStr::from_ptr(name) };
    // SAFETY: the native owner retains the handle through this call.
    let Some(engine) = (unsafe { engine.as_ref() }) else {
        return 0;
    };
    c_int::from(engine.option(id, name))
}
