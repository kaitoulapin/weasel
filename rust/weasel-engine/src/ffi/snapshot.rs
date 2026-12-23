//! Synchronous borrowed views across the C ABI. Rust releases each native
//! allocation after the visitor returns; no snapshot or string escapes.
use std::ffi::{c_char, c_int};
use std::ptr;

use rime_api::SnapshotText;

fn c_str(value: Option<SnapshotText<'_>>) -> *const c_char {
    value.map_or(ptr::null(), SnapshotText::as_ptr)
}

#[repr(C)]
pub struct StatusView {
    schema_id: *const c_char,
    schema_name: *const c_char,
    ascii_mode: c_int,
    composing: c_int,
    disabled: c_int,
    full_shape: c_int,
    simplified: c_int,
    traditional: c_int,
    ascii_punct: c_int,
}
pub(super) fn status_view(status: &rime_api::Status<'_>) -> StatusView {
    StatusView {
        schema_id: c_str(status.schema_id_view()),
        schema_name: c_str(status.schema_name_view()),
        ascii_mode: status.is_ascii_mode.into(),
        composing: status.is_composing.into(),
        disabled: status.is_disabled.into(),
        full_shape: status.is_full_shape.into(),
        simplified: status.is_simplified.into(),
        traditional: status.is_traditional.into(),
        ascii_punct: status.is_ascii_punct.into(),
    }
}
