//! Native UI option read and independent parity-test engine operations.
#[cfg(feature = "native-test-api")]
use std::ffi::c_void;
use std::ffi::{CStr, c_char, c_int};
#[cfg(feature = "native-test-api")]
use std::ptr;

#[cfg(feature = "native-test-api")]
use rime_api::RuntimeRef;
use rime_api::SessionId;

#[cfg(feature = "native-test-api")]
use crate::{KeyEvent, SessionEngine};

use super::NativeEngine;

/// # Safety
/// This borrowed constructor is used for native parity tests.
/// The table must be valid for the opaque handle's lifetime and contain
/// at least the version word. The host owns the loaded librime DLL.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_new(api: *const c_void) -> *mut NativeEngine {
    // SAFETY: the native test host retains the table and serializes access.
    // API validates the native ABI and required frontend slots.
    unsafe { RuntimeRef::from_raw(api) }
        .ok()
        .map(|runtime| Box::into_raw(Box::new(SessionEngine::borrow(runtime))))
        .unwrap_or(ptr::null_mut())
}

/// # Safety
/// A non-null handle must come from weasel_engine_new or weasel_engine_prepare
/// and be freed only once.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_free(engine: *mut NativeEngine) {
    if !engine.is_null() {
        // SAFETY: ownership is returned exactly once by the native RAII owner.
        drop(unsafe { Box::from_raw(engine) });
    }
}

// Each call borrows the engine synchronously. Production requests are
// serialized and dispatched by Rust; independent owners are test-only.
/// # Safety
/// Non-null handle and any string argument must be valid for the call.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_create(engine: *const NativeEngine) -> SessionId {
    // SAFETY: the native owner retains the handle through this call.
    let Some(engine) = (unsafe { engine.as_ref() }) else {
        return 0;
    };
    engine.create()
}

/// # Safety
/// Non-null handle and any string argument must be valid for the call.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_find(engine: *const NativeEngine, id: SessionId) -> c_int {
    // SAFETY: the native owner retains the handle through this call.
    let Some(engine) = (unsafe { engine.as_ref() }) else {
        return 0;
    };
    c_int::from(engine.find(id))
}

/// # Safety
/// Engine must be live and schema must be a NUL-terminated string.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_select_schema(
    engine: *const NativeEngine,
    id: SessionId,
    schema: *const c_char,
) -> c_int {
    // SAFETY: the caller retains the engine throughout this call.
    let Some(engine) = (unsafe { engine.as_ref() }) else {
        return 0;
    };
    if schema.is_null() {
        return 0;
    }
    // SAFETY: the caller supplies a live NUL-terminated schema ID.
    c_int::from(engine.select_schema(id, unsafe { CStr::from_ptr(schema) }))
}

/// # Safety
/// Non-null handle and any string argument must be valid for the call.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_destroy(
    engine: *const NativeEngine,
    id: SessionId,
) -> c_int {
    // SAFETY: the native owner retains the handle through this call.
    let Some(engine) = (unsafe { engine.as_ref() }) else {
        return 0;
    };
    c_int::from(engine.destroy(id))
}

/// # Safety
/// Non-null handle and any string argument must be valid for the call.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_commit(engine: *const NativeEngine, id: SessionId) -> c_int {
    // SAFETY: the native owner retains the handle through this call.
    let Some(engine) = (unsafe { engine.as_ref() }) else {
        return 0;
    };
    c_int::from(engine.commit(id))
}

/// # Safety
/// Non-null handle and any string argument must be valid for the call.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_clear(engine: *const NativeEngine, id: SessionId) {
    // SAFETY: the native owner retains the handle through this call.
    let Some(engine) = (unsafe { engine.as_ref() }) else {
        return;
    };
    engine.clear(id)
}

/// # Safety
/// Non-null handle and any string argument must be valid for the call.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_select(
    engine: *const NativeEngine,
    id: SessionId,
    index: usize,
) -> c_int {
    // SAFETY: the native owner retains the handle through this call.
    let Some(engine) = (unsafe { engine.as_ref() }) else {
        return 0;
    };
    c_int::from(engine.select(id, index))
}

/// # Safety
/// Non-null handle and any string argument must be valid for the call.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_highlight(
    engine: *const NativeEngine,
    id: SessionId,
    index: usize,
) -> c_int {
    // SAFETY: the native owner retains the handle through this call.
    let Some(engine) = (unsafe { engine.as_ref() }) else {
        return 0;
    };
    c_int::from(engine.highlight(id, index))
}

/// # Safety
/// Non-null handle and any string argument must be valid for the call.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_change_page(
    engine: *const NativeEngine,
    id: SessionId,
    backward: c_int,
) -> c_int {
    // SAFETY: the native owner retains the handle through this call.
    let Some(engine) = (unsafe { engine.as_ref() }) else {
        return 0;
    };
    c_int::from(engine.change_page(id, backward != 0))
}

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

/// # Safety
/// Non-null handle and any string argument must be valid for the call.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_set_option(
    engine: *const NativeEngine,
    id: SessionId,
    name: *const c_char,
    enabled: c_int,
) {
    if name.is_null() {
        return;
    }
    // SAFETY: native name is a NUL-terminated string valid for this call.
    let name = unsafe { CStr::from_ptr(name) };
    // SAFETY: the native owner retains the handle through this call.
    let Some(engine) = (unsafe { engine.as_ref() }) else {
        return;
    };
    engine.set_option(id, name, enabled != 0)
}

/// # Safety
/// Non-null handle must remain valid for this call.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_process_key(
    engine: *const NativeEngine,
    id: SessionId,
    code: u16,
    modifiers: u16,
) -> c_int {
    // SAFETY: the native owner retains the handle through this call.
    let Some(engine) = (unsafe { engine.as_ref() }) else {
        return 0;
    };
    c_int::from(engine.process_key(id, KeyEvent { code, modifiers }))
}
