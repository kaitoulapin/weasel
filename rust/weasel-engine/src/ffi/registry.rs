//! Native UI registry lookups and independent parity-test operations.
use crate::registry::{IpcId, SessionRegistry};
use rime_api::SessionId;
#[cfg(feature = "native-test-api")]
use std::ffi::{CStr, c_char, c_int};

#[cfg(feature = "native-test-api")]
use super::NativeEngine;

#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub extern "C" fn weasel_sessions_new(pid: u32) -> *mut SessionRegistry {
    Box::into_raw(Box::new(SessionRegistry::new(pid)))
}

/// # Safety
/// Non-null registry must be a live, uniquely owned pointer from weasel_sessions_new.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_sessions_free(registry: *mut SessionRegistry) {
    if !registry.is_null() {
        // SAFETY: the native RAII owner returns ownership once.
        drop(unsafe { Box::from_raw(registry) });
    }
}

/// # Safety
/// The registry must be live and uniquely accessible.
/// The engine must also be live and must not alias the registry.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_sessions_create(
    registry: *mut SessionRegistry,
    engine: *const NativeEngine,
) -> IpcId {
    // SAFETY: native dispatch serializes access to this independent owner.
    let Some(registry) = (unsafe { registry.as_mut() }) else {
        return 0;
    };
    // SAFETY: the native caller retains the separately owned engine.
    let Some(engine) = (unsafe { engine.as_ref() }) else {
        return 0;
    };
    registry.create(engine)
}

/// # Safety
/// The registry must be live and borrowed for the duration of this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_sessions_lookup(
    registry: *const SessionRegistry,
    id: IpcId,
) -> SessionId {
    // SAFETY: native dispatch serializes access to this independent owner.
    let Some(registry) = (unsafe { registry.as_ref() }) else {
        return 0;
    };
    registry.lookup(id)
}

/// # Safety
/// The registry must be live and uniquely accessible.
/// The engine must also be live and must not alias the registry.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_sessions_remove(
    registry: *mut SessionRegistry,
    engine: *const NativeEngine,
    id: IpcId,
) {
    // SAFETY: native dispatch serializes access to this independent owner.
    let Some(registry) = (unsafe { registry.as_mut() }) else {
        return;
    };
    // SAFETY: the native caller retains the separately owned engine.
    let Some(engine) = (unsafe { engine.as_ref() }) else {
        return;
    };
    registry.remove(engine, id);
}

/// # Safety
/// The registry must be live and uniquely accessible.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_sessions_clear(
    registry: *mut SessionRegistry,
    engine: *const NativeEngine,
) {
    // SAFETY: native dispatch serializes access to this independent owner.
    let Some(registry) = (unsafe { registry.as_mut() }) else {
        return;
    };
    // SAFETY: the separately owned engine remains live during cleanup.
    let Some(engine) = (unsafe { engine.as_ref() }) else {
        return;
    };
    registry.close_all(engine);
}

/// # Safety
/// The registry must be live and borrowed for the duration of this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_sessions_active(registry: *const SessionRegistry) -> IpcId {
    // SAFETY: native dispatch serializes access to this independent owner.
    let Some(registry) = (unsafe { registry.as_ref() }) else {
        return 0;
    };
    registry.active()
}

/// # Safety
/// The registry must be live and uniquely accessible.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_sessions_set_active(registry: *mut SessionRegistry, id: IpcId) {
    // SAFETY: native dispatch serializes access to this independent owner.
    let Some(registry) = (unsafe { registry.as_mut() }) else {
        return;
    };
    registry.set_active(id);
}

/// # Safety
/// The registry must be live and uniquely accessible.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_sessions_set_global_ascii(
    registry: *mut SessionRegistry,
    value: c_int,
) {
    // SAFETY: native dispatch serializes access to this independent owner.
    let Some(registry) = (unsafe { registry.as_mut() }) else {
        return;
    };
    registry.set_global_ascii(value != 0);
}

/// # Safety
/// The registry must be live and uniquely accessible.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_sessions_record_ascii(
    registry: *mut SessionRegistry,
    id: IpcId,
    value: c_int,
) {
    // SAFETY: native dispatch serializes access to this independent owner.
    let Some(registry) = (unsafe { registry.as_mut() }) else {
        return;
    };
    registry.record_ascii(id, value != 0);
}

/// # Safety
/// The registry must be live and uniquely accessible.
/// The engine must also be live and must not alias the registry.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_sessions_observe_ascii(
    registry: *mut SessionRegistry,
    engine: *const NativeEngine,
    id: IpcId,
    value: c_int,
) {
    // SAFETY: native dispatch serializes access to this independent owner.
    let Some(registry) = (unsafe { registry.as_mut() }) else {
        return;
    };
    // SAFETY: the native caller retains the separately owned engine.
    let Some(engine) = (unsafe { engine.as_ref() }) else {
        return;
    };
    registry.observe_ascii(engine, id, value != 0);
}

/// # Safety
/// The registry must be live and borrowed for the duration of this call.
/// The engine must also be live and must not alias the registry.
/// A non-null name must be a live NUL-terminated string.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_sessions_set_option(
    registry: *const SessionRegistry,
    engine: *const NativeEngine,
    id: IpcId,
    name: *const c_char,
    value: c_int,
) {
    // SAFETY: native dispatch serializes access to this independent owner.
    let Some(registry) = (unsafe { registry.as_ref() }) else {
        return;
    };
    // SAFETY: the native caller retains the separately owned engine.
    let Some(engine) = (unsafe { engine.as_ref() }) else {
        return;
    };
    if !name.is_null() {
        // SAFETY: the caller supplied a live NUL-terminated string.
        registry.set_option(engine, id, unsafe { CStr::from_ptr(name) }, value != 0);
    }
}

/// # Safety
/// The registry must be live and borrowed for the duration of this call.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_sessions_synced(
    registry: *const SessionRegistry,
    id: IpcId,
) -> c_int {
    // SAFETY: native dispatch serializes access to this independent owner.
    let Some(registry) = (unsafe { registry.as_ref() }) else {
        return 0;
    };
    registry.synced(id).into()
}

/// # Safety
/// The registry must be live and uniquely accessible.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_sessions_set_synced(
    registry: *mut SessionRegistry,
    id: IpcId,
    value: c_int,
) {
    // SAFETY: native dispatch serializes access to this independent owner.
    let Some(registry) = (unsafe { registry.as_mut() }) else {
        return;
    };
    registry.set_synced(id, value != 0);
}
