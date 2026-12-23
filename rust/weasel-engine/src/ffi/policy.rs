//! Synchronous policy bridge. The policy has its own owner, separate from
//! the runtime, so calling it from a native snapshot visitor is valid.
use super::NativeEngine;
use crate::policy::Policy;
use rime_api::Config;
use rime_api::SessionId;
use std::ffi::c_int;
#[cfg(feature = "native-test-api")]
use std::ffi::{CStr, c_char};

#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub extern "C" fn weasel_policy_new() -> *mut Policy {
    Box::into_raw(Box::new(Policy::default()))
}

/// # Safety
/// A non-null handle must be owned and freed exactly once.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_policy_free(policy: *mut Policy) {
    if !policy.is_null() {
        // SAFETY: the native unique_ptr transfers ownership back.
        drop(unsafe { Box::from_raw(policy) });
    }
}

/// # Safety
/// Both handles must be live; the policy must be uniquely accessible.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_policy_load_apps(
    policy: *mut Policy,
    config: *const Config<'static>,
) {
    // SAFETY: the caller guarantees the separate handle lifetimes.
    if let (Some(policy), Some(config)) = unsafe { (policy.as_mut(), config.as_ref()) } {
        policy.load_app_options(config);
    }
}

/// # Safety
/// Handles and the NUL-terminated application name must remain live.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_policy_configure_client(
    policy: *const Policy,
    engine: *const NativeEngine,
    id: SessionId,
    app: *const c_char,
    inline: c_int,
) {
    // SAFETY: these are borrowed independent handles for the call.
    if let (Some(policy), Some(engine), false) =
        unsafe { (policy.as_ref(), engine.as_ref(), app.is_null()) }
    {
        policy.configure_client(engine, id, unsafe { CStr::from_ptr(app) }, inline != 0);
    }
}

/// # Safety
/// The runtime must be live and calls serialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_policy_set_inline(
    engine: *const NativeEngine,
    id: SessionId,
    inline: c_int,
) {
    // SAFETY: the caller retains the runtime handle.
    if let Some(engine) = unsafe { engine.as_ref() } {
        Policy::set_inline(engine, id, inline != 0);
    }
}

/// # Safety
/// Both handles must be live; the policy must be uniquely accessible.
/// Returns -1 if the cached application is unchanged, otherwise 0 or 1.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_policy_inline(
    policy: *mut Policy,
    engine: *const NativeEngine,
    id: SessionId,
    force: c_int,
    base: c_int,
) -> c_int {
    // SAFETY: the native caller serializes access to each independent owner.
    let (Some(policy), Some(engine)) = (unsafe { policy.as_mut() }, unsafe { engine.as_ref() })
    else {
        return -1;
    };
    policy
        .inline(engine, id, force != 0, base != 0)
        .map_or(-1, c_int::from)
}

/// # Safety
/// Both handles must be live and separately accessible for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_policy_apply_inline(
    policy: *mut Policy,
    engine: *const NativeEngine,
    id: SessionId,
    force: c_int,
    base: c_int,
    current: c_int,
    has_ui: c_int,
) -> c_int {
    // SAFETY: native dispatch serializes access to the independent owners.
    let (Some(policy), Some(engine)) = (unsafe { policy.as_mut() }, unsafe { engine.as_ref() })
    else {
        return (current != 0).into();
    };
    policy
        .apply_inline(engine, id, force != 0, base != 0, current != 0, has_ui != 0)
        .into()
}

/// # Safety
/// Both handles must be live; the policy must be uniquely accessible.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_policy_load_notifications(
    policy: *mut Policy,
    config: *const Config<'static>,
    initialize: c_int,
) {
    // SAFETY: the caller retains both handles for the call.
    if let (Some(policy), Some(config)) = unsafe { (policy.as_mut(), config.as_ref()) } {
        policy.load_notifications(config, initialize != 0);
    }
}

/// # Safety
/// The policy must be live.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_policy_schema_notice(policy: *const Policy) -> c_int {
    // SAFETY: the caller retains the policy for the call.
    unsafe { policy.as_ref() }
        .is_some_and(Policy::schema_notice)
        .into()
}

/// # Safety
/// Policy, strings and writable show flag must remain live.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_policy_notice(
    policy: *const Policy,
    kind: *const c_char,
    value: *const c_char,
    option: *const c_char,
    adding: c_int,
    counting: c_int,
    show: *mut c_int,
) -> c_int {
    if kind.is_null() || value.is_null() || option.is_null() || show.is_null() {
        return 0;
    }
    // SAFETY: the caller retains all input strings and the output flag.
    let Some(policy) = (unsafe { policy.as_ref() }) else {
        return 0;
    };
    let (kind, value, option) = unsafe {
        (
            CStr::from_ptr(kind),
            CStr::from_ptr(value),
            CStr::from_ptr(option),
        )
    };
    let (notice, visible) = policy.notice(
        kind.to_bytes(),
        value.to_bytes(),
        option.to_bytes(),
        adding != 0,
        counting != 0,
    );
    unsafe { show.write(visible.into()) };
    notice as c_int
}
