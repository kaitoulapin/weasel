//! Synchronous policy bridge. The policy has its own owner, separate from
//! the runtime, so calling it from a native snapshot visitor is valid.
use super::NativeEngine;
use super::config::WeaselConfig;
use crate::policy::Policy;
use rime_api::SessionId;
use std::ffi::c_int;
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
    config: *const WeaselConfig<'static>,
    initialize: c_int,
) {
    // SAFETY: the caller retains both handles for the call.
    if let (Some(policy), Some(config)) = unsafe { (policy.as_mut(), config.as_ref()) }
        && let Some(config) = config.get()
    {
        policy.load_notifications(config, initialize != 0);
    }
}
