//! Bridge the existing Windows handler to the reusable rime-api configuration
//! and property wrappers. Config handles own their native allocation in Rust.
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::{ptr, slice};

use librime_sys::{RimeConfig, RimeSessionId};
use rime_api::Config;

use crate::SessionEngine;

type NativeEngine = SessionEngine<'static>;
type NativeConfig = Config<'static>;
type EntryVisitor = unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int;

/// # Safety
/// Engine and NUL-terminated ID must be valid. The result must be freed before
/// the engine is finalized, and never shared between concurrent requests.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_config_open(
    engine: *const NativeEngine,
    id: *const c_char,
    schema: c_int,
) -> *mut NativeConfig {
    if id.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: caller retains engine and ID for this call.
    let Some(engine) = (unsafe { engine.as_ref() }) else {
        return ptr::null_mut();
    };
    let id = unsafe { CStr::from_ptr(id) };
    let Some(runtime) = engine.runtime() else {
        return ptr::null_mut();
    };
    let config = if schema != 0 {
        runtime.open_schema_cstr(id)
    } else {
        runtime.open_config_cstr(id)
    };
    config
        .ok()
        .flatten()
        .map(|config| Box::into_raw(Box::new(config)))
        .unwrap_or(ptr::null_mut())
}

/// # Safety
/// A non-null config must be an owning handle from config_open, freed once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_config_free(config: *mut NativeConfig) {
    if !config.is_null() {
        // SAFETY: the C++ RAII owner transfers ownership back exactly once.
        drop(unsafe { Box::from_raw(config) });
    }
}

/// # Safety
/// The returned pointer is a temporary read-only borrow for the existing
/// native style resolver. It must not be freed, mutated, or retained.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_config_raw(config: *const NativeConfig) -> *mut RimeConfig {
    // SAFETY: the caller guarantees the borrow lifetime and read-only access.
    unsafe {
        config
            .as_ref()
            .map_or(ptr::null_mut(), |config| config.as_raw())
    }
}

/// # Safety
/// Handle and key must be valid, output must point to writable int storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_config_bool(
    config: *const NativeConfig,
    key: *const c_char,
    output: *mut c_int,
) -> c_int {
    if key.is_null() || output.is_null() {
        return 0;
    }
    // SAFETY: caller retains the open config and its NUL-terminated key.
    let Some(config) = (unsafe { config.as_ref() }) else {
        return 0;
    };
    let key = unsafe { CStr::from_ptr(key) };
    let Ok(Some(value)) = config.boolean_cstr(key) else {
        return 0;
    };
    // SAFETY: caller supplies writable output for this call.
    unsafe { output.write(value.into()) };
    1
}

/// # Safety
/// Handle and key must be valid, output must point to writable int storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_config_int(
    config: *const NativeConfig,
    key: *const c_char,
    output: *mut c_int,
) -> c_int {
    if key.is_null() || output.is_null() {
        return 0;
    }
    // SAFETY: caller retains the open config and its NUL-terminated key.
    let Some(config) = (unsafe { config.as_ref() }) else {
        return 0;
    };
    let key = unsafe { CStr::from_ptr(key) };
    let Ok(Some(value)) = config.integer_cstr(key) else {
        return 0;
    };
    // SAFETY: caller supplies writable output for this call.
    unsafe { output.write(value) };
    1
}

/// # Safety
/// Handle, key and writable buffer must be valid for their stated lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_config_string(
    config: *const NativeConfig,
    key: *const c_char,
    buffer: *mut c_char,
    capacity: usize,
) -> c_int {
    if key.is_null() || buffer.is_null() || capacity == 0 || capacity > isize::MAX as usize {
        return 0;
    }
    // SAFETY: the caller retains these arguments for the synchronous copy.
    let Some(config) = (unsafe { config.as_ref() }) else {
        return 0;
    };
    let key = unsafe { CStr::from_ptr(key) };
    let buffer = unsafe { slice::from_raw_parts_mut(buffer.cast::<u8>(), capacity) };
    config.string_into(key, buffer).unwrap_or(false).into()
}

/// # Safety
/// Handle and NUL-terminated key must be valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_config_is_map(
    config: *const NativeConfig,
    key: *const c_char,
) -> c_int {
    if key.is_null() {
        return 0;
    }
    // SAFETY: caller retains the open config and its NUL-terminated key.
    let Some(config) = (unsafe { config.as_ref() }) else {
        return 0;
    };
    config
        .is_map_cstr(unsafe { CStr::from_ptr(key) })
        .unwrap_or(false)
        .into()
}

/// # Safety
/// Handle, key and visitor must remain valid. Visitor must not unwind or
/// retain pointers; returning zero stops traversal.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_config_visit_entries(
    config: *const NativeConfig,
    key: *const c_char,
    list: c_int,
    user: *mut c_void,
    visitor: Option<EntryVisitor>,
) -> c_int {
    if key.is_null() {
        return 0;
    }
    // SAFETY: caller retains the config and key throughout the traversal.
    let (Some(config), Some(visit)) = (unsafe { config.as_ref() }, visitor) else {
        return 0;
    };
    let key = unsafe { CStr::from_ptr(key) };
    let Ok(Some(entries)) = config.entries_cstr(key, list != 0) else {
        return 0;
    };
    // The native iterator has already been closed. Each copied path remains
    // valid during nested config reads and iteration.
    for entry in entries {
        let key = entry.key.and_then(|key| CString::new(key).ok());
        let Ok(path) = CString::new(entry.path) else {
            return 0;
        };
        // SAFETY: both strings stay live throughout the callback.
        if unsafe {
            visit(
                user,
                key.as_ref().map_or(ptr::null(), |key| key.as_ptr()),
                path.as_ptr(),
            )
        } == 0
        {
            break;
        }
    }
    1
}

/// # Safety
/// Engine, name and output buffer must remain valid for the synchronous call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_get_property(
    engine: *const NativeEngine,
    id: RimeSessionId,
    name: *const c_char,
    buffer: *mut c_char,
    capacity: usize,
) -> c_int {
    if name.is_null() || buffer.is_null() || capacity == 0 || capacity > isize::MAX as usize {
        return 0;
    }
    // SAFETY: caller retains engine, name and writable buffer.
    let Some(engine) = (unsafe { engine.as_ref() }) else {
        return 0;
    };
    let name = unsafe { CStr::from_ptr(name) };
    let buffer = unsafe { slice::from_raw_parts_mut(buffer.cast::<u8>(), capacity) };
    let Some(runtime) = engine.runtime() else {
        return 0;
    };
    runtime
        .property_into(id, name, buffer)
        .unwrap_or(false)
        .into()
}

/// # Safety
/// Engine, name and value must remain valid during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_set_property(
    engine: *const NativeEngine,
    id: RimeSessionId,
    name: *const c_char,
    value: *const c_char,
) {
    if name.is_null() || value.is_null() {
        return;
    }
    // SAFETY: caller supplies live engine and NUL-terminated strings.
    let Some(engine) = (unsafe { engine.as_ref() }) else {
        return;
    };
    let (name, value) = unsafe { (CStr::from_ptr(name), CStr::from_ptr(value)) };
    if let Some(runtime) = engine.runtime() {
        let _ = runtime.set_property(id, name, value);
    }
}
