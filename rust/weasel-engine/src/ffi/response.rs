//! Borrowed UTF-16 input and caller-owned output buffers.
use super::NativeEngine;
#[cfg(feature = "native-test-api")]
use crate::response::{Response, Status};
use crate::{
    registry::{IpcId, SessionRegistry},
    response::assembly::{self, Options, PreeditMode},
};
use std::{
    ffi::{c_int, c_void},
    slice,
};

#[repr(C)]
#[derive(Clone, Copy)]
pub struct WideText {
    data: *const u16,
    len: usize,
}

impl WideText {
    // Null represents absence; a present empty string has a non-null pointer.
    unsafe fn borrow(&self) -> Option<&[u16]> {
        if self.data.is_null() || self.len > isize::MAX as usize / 2 {
            return None;
        }
        // SAFETY: caller retains the wide string storage for the encode call.
        Some(unsafe { slice::from_raw_parts(self.data, self.len) })
    }
}

#[cfg(feature = "native-test-api")]
#[repr(C)]
pub struct ResponseView {
    commit: WideText,
    schema: WideText,
    preedit: WideText,
    suffix: WideText,
    candidates: WideText,
    style: WideText,
    status_flags: u32,
    context_action: c_int,
    cursor_present: c_int,
    cursor: [c_int; 3],
    inline_preedit: c_int,
    reserve_mark_space: c_int,
}

#[cfg(feature = "native-test-api")]
#[repr(C)]
pub struct ResponseLengths {
    header: usize,
    body: usize,
}

/// # Safety
/// All non-null input slices must be live for the call. The two output
/// buffers and lengths must be writable, mutually disjoint and not overlap
/// input storage. Neither input nor output is retained by Rust.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_response_encode(
    view: *const ResponseView,
    header: *mut u16,
    header_capacity: usize,
    body: *mut u16,
    body_capacity: usize,
    lengths: *mut ResponseLengths,
) -> c_int {
    if header.is_null()
        || body.is_null()
        || lengths.is_null()
        || header_capacity > isize::MAX as usize / 2
        || body_capacity > isize::MAX as usize / 2
    {
        return 0;
    }
    // SAFETY: caller retains a valid view and all referenced strings.
    let Some(view) = (unsafe { view.as_ref() }) else {
        return 0;
    };
    let response = unsafe {
        Response {
            commit: view.commit.borrow(),
            status: view.schema.borrow().map(|schema| Status {
                schema,
                ascii: view.status_flags & 1 != 0,
                composing: view.status_flags & 2 != 0,
                disabled: view.status_flags & 4 != 0,
                full_shape: view.status_flags & 8 != 0,
            }),
            context_action: view.context_action != 0,
            preedit: view.preedit.borrow(),
            preedit_suffix: view.suffix.borrow().unwrap_or_default(),
            candidates: view.candidates.borrow(),
            inline_preedit: view.inline_preedit != 0,
            reserve_mark_space: view.reserve_mark_space != 0,
            style: view.style.borrow(),
            cursor: (view.cursor_present != 0).then_some(view.cursor),
        }
    };
    // SAFETY: both writable slices are disjoint from each other and inputs.
    let (header, body) = unsafe {
        (
            slice::from_raw_parts_mut(header, header_capacity),
            slice::from_raw_parts_mut(body, body_capacity),
        )
    };
    let Some((header, body)) = response.encode(header, body) else {
        return 0;
    };
    // SAFETY: caller supplies writable lengths.
    unsafe { lengths.write(ResponseLengths { header, body }) };
    1
}

#[repr(C)]
pub struct AssemblyOptions {
    mark: WideText,
    preedit_type: c_int,
    label_enabled: c_int,
    comment_enabled: c_int,
    inline_preedit: c_int,
    reserve_mark_space: c_int,
}

type FormatLabel = unsafe extern "C" fn(*mut c_void, *const u16, usize, *mut u16, usize) -> c_int;
type EncodeStyle = unsafe extern "C" fn(*mut c_void, *mut WideText) -> c_int;
type Output = unsafe extern "C" fn(*mut c_void, *const u16, usize, *const u16, usize) -> c_int;

/// # Safety
/// Engine, registry, options and borrowed mark must remain live for the call.
/// The registry is exclusively borrowed. Callbacks must not reenter either
/// handle, retain buffers, or unwind across the ABI. The style callback must
/// keep its returned text live until this call returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_build_response(
    engine: *const NativeEngine,
    registry: *mut SessionRegistry,
    ipc_id: IpcId,
    options: *const AssemblyOptions,
    user: *mut c_void,
    format_label: Option<FormatLabel>,
    encode_style: Option<EncodeStyle>,
    output: Option<Output>,
) -> c_int {
    // SAFETY: all three pointers are retained by the native caller.
    let (Some(engine), Some(registry), Some(view), Some(format), Some(style), Some(output)) = (
        unsafe { engine.as_ref() },
        unsafe { registry.as_mut() },
        unsafe { options.as_ref() },
        format_label,
        encode_style,
        output,
    ) else {
        return 0;
    };
    // SAFETY: mark is immutable and retained until assembly returns.
    let mark = unsafe { view.mark.borrow() }.unwrap_or_default();
    let options = Options {
        mark,
        preedit_mode: match view.preedit_type {
            0 => Some(PreeditMode::Composition),
            1 => Some(PreeditMode::Preview),
            2 => Some(PreeditMode::PreviewAll),
            _ => None,
        },
        label_enabled: view.label_enabled != 0,
        comment_enabled: view.comment_enabled != 0,
        inline_preedit: view.inline_preedit != 0,
        reserve_mark_space: view.reserve_mark_space != 0,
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
        || {
            let mut result = WideText {
                data: std::ptr::null(),
                len: 0,
            };
            // SAFETY: callback writes a temporary borrowed view, owned by the caller.
            if unsafe { style(user, &mut result) } == 0 {
                return None;
            }
            // SAFETY: copy the returned bytes before invoking another callback.
            unsafe { result.borrow() }.map(<[u16]>::to_vec)
        },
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
