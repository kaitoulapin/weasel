//! Typed operations on the independent Rust state owners.
use super::{bridge::generated::WeaselServiceState, config::WeaselConfig};
use crate::{EnginePolicy, Presentation, ServiceState, SessionEngine, SessionRegistry};
use crate::{
    dispatch::{self, Command},
    service,
};
use std::ffi::CStr;

// These entry points are unsafe to invoke from a foreign caller because C++
// must retain each referenced owner and serialize its access. CXX constructs
// the borrows; all operation implementations use ordinary safe Rust.

/// # Safety
/// Caller retains the registry under the dispatch gate.
pub(super) unsafe fn session_lookup(registry: &SessionRegistry, id: u32) -> usize {
    registry.lookup(id)
}

/// # Safety
/// Caller retains the registry under the dispatch gate.
pub(super) unsafe fn active_session(registry: &SessionRegistry) -> u32 {
    registry.active()
}

/// # Safety
/// Caller retains the engine under the dispatch gate.
pub(super) unsafe fn engine_option(engine: &SessionEngine, id: usize, name: &[u8]) -> bool {
    CStr::from_bytes_with_nul(name).is_ok_and(|name| engine.option(id, name))
}

/// # Safety
/// Caller retains the engine under the dispatch gate.
pub(super) unsafe fn tray_refresh_delayed(engine: &SessionEngine, id: usize) -> bool {
    dispatch::tray_delayed(engine, id)
}

/// # Safety
/// Engine and registry are disjoint owners; the caller serializes access.
pub(super) unsafe fn set_ascii_mode(
    engine: &SessionEngine,
    registry: &mut SessionRegistry,
    id: u32,
    enabled: bool,
) -> u32 {
    dispatch::dispatch(
        engine,
        registry,
        id,
        Command::SetOption(c"ascii_mode", enabled),
    )
    .target()
}

/// # Safety
/// Caller retains the engine under the dispatch gate.
pub(super) unsafe fn policy_set_inline(engine: &SessionEngine, id: usize, inline: bool) {
    EnginePolicy::set_inline(engine, id, inline);
}

/// # Safety
/// Policy and engine are live, disjoint owners; access is serialized.
pub(super) unsafe fn policy_apply_inline(
    policy: &mut EnginePolicy,
    engine: &SessionEngine,
    id: usize,
    force: bool,
    base: bool,
    current: bool,
    has_ui: bool,
) -> bool {
    policy.apply_inline(engine, id, force, base, current, has_ui)
}

/// # Safety
/// The configuration is live for this call and policy is uniquely accessible.
pub(super) unsafe fn policy_load_notifications(
    policy: &mut EnginePolicy,
    config: &WeaselConfig<'_>,
    initialize: bool,
) {
    if let Some(config) = config.get() {
        policy.load_notifications(config, initialize);
    }
}

/// # Safety
/// Both owners are live and borrowed for this call.
pub(super) unsafe fn schema_timeout(state: &Presentation, policy: &EnginePolicy) -> i32 {
    state.schema_timeout(policy)
}

fn state(value: ServiceState) -> WeaselServiceState {
    match value {
        ServiceState::Stopped => WeaselServiceState::Stopped,
        ServiceState::Ready => WeaselServiceState::Ready,
        ServiceState::DeployerRunning => WeaselServiceState::DeployerRunning,
        ServiceState::MaintenanceFinished => WeaselServiceState::MaintenanceFinished,
        ServiceState::Failed => WeaselServiceState::Failed,
    }
}

/// # Safety
/// The two owners are exclusively accessible. No config or snapshot may
/// borrow the engine being stopped.
pub(super) unsafe fn engine_service_stop(
    engine: &mut SessionEngine,
    registry: &mut SessionRegistry,
) -> WeaselServiceState {
    state(service::stop(engine, registry))
}

/// # Safety
/// Caller retains the engine under the dispatch gate.
pub(super) unsafe fn engine_service_state(engine: &SessionEngine) -> WeaselServiceState {
    state(engine.service_state())
}
