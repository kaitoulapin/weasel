//! Temporary C++ output boundary; assembly is entirely safe Rust.
use super::NativeEngine;
use crate::{
    build_response,
    registry::{IpcId, SessionRegistry},
};
use std::ffi::{c_int, c_void};
use weasel_core::Style;

type Output = unsafe extern "C" fn(*mut c_void, *const u16, usize, *const u16, usize) -> c_int;

/// # Safety
/// Engine, registry and style must remain live for the call. The registry
/// is exclusively borrowed. The callback cannot retain the output or unwind.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_build_response(
    engine: *const NativeEngine,
    registry: *mut SessionRegistry,
    ipc_id: IpcId,
    style: *const Style,
    independent_render_mode: u8,
    user: *mut c_void,
    output: Option<Output>,
) -> c_int {
    // SAFETY: all pointers are retained by the native caller.
    let (Some(engine), Some(registry), Some(style), Some(output)) = (
        unsafe { engine.as_ref() },
        unsafe { registry.as_mut() },
        unsafe { style.as_ref() },
        output,
    ) else {
        return 0;
    };
    let Some(response) = build_response(
        engine,
        registry,
        ipc_id,
        style,
        independent_render_mode,
        false,
    ) else {
        return 0;
    };
    // SAFETY: the response owns all output buffers until the callback returns.
    unsafe {
        output(
            user,
            response.header.as_ptr(),
            response.header_len,
            response.body.as_ptr(),
            response.body.len(),
        )
    }
}
