//! Bridge the existing Windows handler to the reusable rime-api configuration
//! and property wrappers. Config handles own their native allocation in Rust.
use std::ffi::{CStr, c_char, c_int};
use std::{ptr, slice};

use super::NativeEngine;
use rime_api::Config;
type NativeConfig = Config<'static>;
/// # Safety
/// Engine and NUL-terminated ID must be valid. The result must be freed before
/// the engine is finalized, and never shared between concurrent requests.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_config_open(
    engine: *const NativeEngine,
    id: *const c_char,
) -> *mut NativeConfig {
    if id.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: caller retains engine and ID for this call.
    let Some(engine) = (unsafe { engine.as_ref() }) else {
        return ptr::null_mut();
    };
    // SAFETY: the configuration ID is a live, NUL-terminated string.
    let id = unsafe { CStr::from_ptr(id) };
    let Some(runtime) = engine.runtime() else {
        return ptr::null_mut();
    };
    let config = runtime.open_config_cstr(id);
    config
        .ok()
        .flatten()
        // Erase the borrowed lifetime only here at the foreign ABI. The C++
        // RAII handle must be released before its owning runtime stops.
        .map(|config| Box::into_raw(Box::new(config)).cast::<NativeConfig>())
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
    // SAFETY: the caller retains a NUL-terminated key through the call.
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
    // SAFETY: the caller retains a NUL-terminated key through the call.
    let key = unsafe { CStr::from_ptr(key) };
    let Ok(Some(value)) = config.integer_cstr(key) else {
        return 0;
    };
    // SAFETY: caller supplies writable output for this call.
    unsafe { output.write(value) };
    1
}

/// # Safety
/// Handle and NUL-terminated key remain live. Buffer must be initialized,
/// writable for capacity bytes, and disjoint from the other arguments.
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
    // SAFETY: the caller retains a NUL-terminated key through the call.
    let key = unsafe { CStr::from_ptr(key) };
    // SAFETY: the initialized buffer is exclusively writable for capacity bytes.
    let buffer = unsafe { slice::from_raw_parts_mut(buffer.cast::<u8>(), capacity) };
    config.string_into(key, buffer).unwrap_or(false).into()
}
