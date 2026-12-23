//! Native UI registry lookups and independent parity-test operations.
use crate::registry::{IpcId, SessionRegistry};
use rime_api::SessionId;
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
/// The registry must be live and borrowed for the duration of this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_sessions_active(registry: *const SessionRegistry) -> IpcId {
    // SAFETY: native dispatch serializes access to this independent owner.
    let Some(registry) = (unsafe { registry.as_ref() }) else {
        return 0;
    };
    registry.active()
}
