//! Borrowed UTF-16 input and caller-owned output buffers.
use crate::response::{Response, Status};
use std::{ffi::c_int, slice};

#[repr(C)]
#[derive(Clone, Copy)]
struct WideText {
    data: *const u16,
    len: usize,
}

impl WideText {
    // Null represents absence; a present empty string has a non-null pointer.
    unsafe fn borrow<'a>(&self) -> Option<&'a [u16]> {
        if self.data.is_null() || self.len > isize::MAX as usize / 2 {
            return None;
        }
        // SAFETY: caller retains the wide string storage for the encode call.
        Some(unsafe { slice::from_raw_parts(self.data, self.len) })
    }
}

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

#[repr(C)]
pub struct ResponseLengths {
    header: usize,
    body: usize,
}

/// # Safety
/// All non-null input slices must be live for the call. The two output
/// buffers and lengths must be writable, mutually disjoint and not overlap
/// input storage. Neither input nor output is retained by Rust.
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
