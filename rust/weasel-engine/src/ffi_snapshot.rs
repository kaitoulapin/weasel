//! Synchronous borrowed views across the C ABI. Rust releases each native
//! allocation after the visitor returns; no snapshot or string escapes.
use std::ffi::{c_char, c_int, c_void};
use std::ptr;

use librime_sys::RimeSessionId;

use crate::{CandidateLabel, Context, NativeText, SessionEngine};

type NativeEngine = SessionEngine<'static>;
type Visitor<T> = unsafe extern "C" fn(*mut c_void, *const T);

fn c_str(value: Option<NativeText<'_>>) -> *const c_char {
    value.map_or(ptr::null(), NativeText::as_ptr)
}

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
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_visit_commit(
    engine: *const NativeEngine,
    id: RimeSessionId,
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
        text: c_str(commit.text()),
    };
    // SAFETY: commit owns the string and both it and view outlive the callback.
    unsafe { visit(user, &view) };
    1
}

/// # Safety
/// Engine and visitor must be valid for the synchronous call. The visitor
/// must not retain any pointer, finalize the runtime, or unwind across the FFI boundary.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_visit_status(
    engine: *const NativeEngine,
    id: RimeSessionId,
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
    let view = StatusView {
        schema_id: c_str(status.schema_id()),
        schema_name: c_str(status.schema_name()),
        ascii_mode: status.ascii_mode().into(),
        composing: status.composing().into(),
        disabled: status.disabled().into(),
        full_shape: status.full_shape().into(),
        simplified: status.simplified().into(),
        traditional: status.traditional().into(),
        ascii_punct: status.ascii_punct().into(),
    };
    // SAFETY: status owns all strings until the visitor returns.
    unsafe { visit(user, &view) };
    1
}

/// # Safety
/// Engine and visitor must be valid for the synchronous call. The visitor
/// must not retain any pointer, finalize the runtime, or unwind across the FFI boundary.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_visit_context(
    engine: *const NativeEngine,
    id: RimeSessionId,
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
    let composition = context.composition();
    let menu = context.menu();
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
    let Some(candidate) = context.candidate(index) else {
        return 0;
    };
    let (label, label_unit) = match candidate.label {
        CandidateLabel::Text(label) => (label.as_ptr(), 0),
        CandidateLabel::Unit(unit) => (ptr::null(), unit),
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
