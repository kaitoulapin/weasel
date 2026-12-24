//! Borrowed UTF-16 input and caller-owned output buffers.
use super::NativeEngine;
use crate::{
    registry::{IpcId, SessionRegistry},
    response::assembly::{self, Options, PreeditMode},
};
use std::ffi::{c_int, c_void};
use weasel_core::Style;

type FormatLabel = unsafe extern "C" fn(*mut c_void, *const u16, usize, *mut u16, usize) -> c_int;
type Output = unsafe extern "C" fn(*mut c_void, *const u16, usize, *const u16, usize) -> c_int;

/// # Safety
/// Engine, registry, the CXX style must remain live for the call.
/// The registry is exclusively borrowed. Callbacks must not reenter either
/// handle, retain buffers, or unwind across the ABI. The style snapshot is immutable throughout.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_build_response(
    engine: *const NativeEngine,
    registry: *mut SessionRegistry,
    ipc_id: IpcId,
    style: *const Style,
    user: *mut c_void,
    format_label: Option<FormatLabel>,
    output: Option<Output>,
) -> c_int {
    // SAFETY: all three pointers are retained by the native caller.
    let (Some(engine), Some(registry), Some(style), Some(format), Some(output)) = (
        unsafe { engine.as_ref() },
        unsafe { registry.as_mut() },
        unsafe { style.as_ref() },
        format_label,
        output,
    ) else {
        return 0;
    };
    let options = Options {
        mark: &style.mark_text,
        preedit_mode: match style.values.preedit_type {
            0 => Some(PreeditMode::Composition),
            1 => Some(PreeditMode::Preview),
            2 => Some(PreeditMode::PreviewAll),
            _ => None,
        },
        label_enabled: style.values.label_font_point > 0,
        comment_enabled: style.values.comment_font_point > 0,
        inline_preedit: style.values.inline_preedit,
        reserve_mark_space: style.values.reserve_mark_space,
    };
    let Some(response) = assembly::assemble(
        engine,
        registry,
        ipc_id,
        &options,
        |label, buffer| {
            // SAFETY: input and output are valid and disjoint for the callback.
            let len = unsafe {
                format(
                    user,
                    label.as_ptr(),
                    label.len(),
                    buffer.as_mut_ptr(),
                    buffer.len(),
                )
            };
            usize::try_from(len).ok().filter(|&len| len < buffer.len())
        },
        || Some(style.encode_archive()),
    ) else {
        return 0;
    };
    // SAFETY: response owns the header and body for the callback duration.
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
