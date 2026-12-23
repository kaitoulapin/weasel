//! Synchronous borrowed views across the C ABI. Rust releases each native
//! allocation after the visitor returns; no snapshot or string escapes.
#[cfg(feature = "native-test-api")]
use std::ffi::c_void;
use std::ffi::{c_char, c_int};
use std::ptr;

#[cfg(feature = "native-test-api")]
use rime_api::SessionId;

#[cfg(feature = "native-test-api")]
use rime_api::Context;
use rime_api::SnapshotText;

#[cfg(feature = "native-test-api")]
use super::NativeEngine;
#[cfg(feature = "native-test-api")]
type Visitor<T> = unsafe extern "C" fn(*mut c_void, *const T);

fn c_str(value: Option<SnapshotText<'_>>) -> *const c_char {
    value.map_or(ptr::null(), SnapshotText::as_ptr)
}

#[cfg(feature = "native-test-api")]
#[repr(C)]
pub struct CommitView {
    text: *const c_char,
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
#[cfg(feature = "native-test-api")]
#[repr(C)]
pub struct ContextView {
    preedit: *const c_char,
    commit_preview: *const c_char,
    length: i32,
    cursor_pos: i32,
    sel_start: i32,
    sel_end: i32,
    num_candidates: usize,
    page_no: i32,
    highlighted: i32,
    is_last_page: c_int,
    snapshot: *const c_void,
}
#[cfg(feature = "native-test-api")]
#[repr(C)]
pub struct CandidateView {
    text: *const c_char,
    comment: *const c_char,
    label: *const c_char,
    label_unit: u16,
}

/// # Safety
/// Engine and visitor must be valid for the synchronous call. The visitor
/// must not retain any pointer, finalize the runtime, or unwind across the FFI boundary.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_visit_commit(
    engine: *const NativeEngine,
    id: SessionId,
    user: *mut c_void,
    visitor: Option<Visitor<CommitView>>,
) -> c_int {
    // SAFETY: the native caller retains the engine until the visitor returns.
    let (Some(engine), Some(visit)) = (unsafe { engine.as_ref() }, visitor) else {
        return 0;
    };
    let Some(commit) = engine.take_commit(id) else {
        return 0;
    };
    let view = CommitView {
        text: c_str(commit.text_view()),
    };
    // SAFETY: commit owns the string and both it and view outlive the callback.
    unsafe { visit(user, &view) };
    1
}

/// # Safety
/// Engine and visitor must be valid for the synchronous call. The visitor
/// must not retain any pointer, finalize the runtime, or unwind across the FFI boundary.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_visit_status(
    engine: *const NativeEngine,
    id: SessionId,
    user: *mut c_void,
    visitor: Option<Visitor<StatusView>>,
) -> c_int {
    // SAFETY: the native caller retains the engine until the visitor returns.
    let (Some(engine), Some(visit)) = (unsafe { engine.as_ref() }, visitor) else {
        return 0;
    };
    let Some(status) = engine.status(id) else {
        return 0;
    };
    let view = status_view(&status);
    // SAFETY: status owns all strings until the visitor returns.
    unsafe { visit(user, &view) };
    1
}

/// # Safety
/// Engine and visitor must be valid for the synchronous call. The visitor
/// must not retain any pointer, finalize the runtime, or unwind across the FFI boundary.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_visit_context(
    engine: *const NativeEngine,
    id: SessionId,
    user: *mut c_void,
    visitor: Option<Visitor<ContextView>>,
) -> c_int {
    // SAFETY: the native caller retains the engine until the visitor returns.
    let (Some(engine), Some(visit)) = (unsafe { engine.as_ref() }, visitor) else {
        return 0;
    };
    let Some(context) = engine.context(id) else {
        return 0;
    };
    let composition = context.composition_view();
    let menu = context.menu_info();
    let view = ContextView {
        preedit: c_str(composition.preedit),
        commit_preview: c_str(context.commit_preview()),
        length: composition.length,
        cursor_pos: composition.cursor_pos,
        sel_start: composition.sel_start,
        sel_end: composition.sel_end,
        num_candidates: menu.num_candidates,
        page_no: menu.page_no,
        highlighted: menu.highlighted,
        is_last_page: menu.is_last_page.into(),
        snapshot: ptr::from_ref(&context).cast(),
    };
    // SAFETY: the view and its context stay alive throughout the callback.
    unsafe { visit(user, &view) };
    1
}

/// # Safety
/// View must be the live view supplied to the context visitor, and output
/// must point to writable CandidateView storage. Result pointers are valid
/// only until that visitor returns.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_candidate_at(
    view: *const ContextView,
    index: usize,
    output: *mut CandidateView,
) -> c_int {
    if output.is_null() {
        return 0;
    }
    // SAFETY: view is only used inside the context visitor.
    let Some(view) = (unsafe { view.as_ref() }) else {
        return 0;
    };
    // SAFETY: snapshot points to the live Rust Context in visit_context.
    let Some(context) = (unsafe { view.snapshot.cast::<Context<'_>>().as_ref() }) else {
        return 0;
    };
    let Some(candidate) = context.candidate_at(index) else {
        return 0;
    };
    // Weasel's legacy wire fallback is a single selection-key byte
    // promoted as native char, or the numbered default label.
    let (label, label_unit) = match candidate.label {
        Some(label) => (label.as_ptr(), 0),
        None => (
            ptr::null(),
            candidate.selection_key.map_or_else(
                || u16::from(b'0') + ((index + 1) % 10) as u16,
                |byte| (byte as c_char) as u16,
            ),
        ),
    };
    // SAFETY: caller provides writable output; borrowed strings remain in Context.
    unsafe {
        output.write(CandidateView {
            text: c_str(candidate.text),
            comment: c_str(candidate.comment),
            label,
            label_unit,
        })
    };
    1
}
