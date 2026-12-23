//! Compact C ABI for request dispatch and client metadata parsing.
use super::NativeEngine;
use crate::dispatch::{self, Command};
use crate::registry::{IpcId, SessionRegistry};
use std::ffi::c_int;

/// # Safety
/// Engine must remain live throughout this synchronous read.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_tray_refresh_delayed(
    engine: *const NativeEngine,
    session: rime_api::SessionId,
) -> c_int {
    // SAFETY: caller retains engine.
    unsafe { engine.as_ref() }
        .is_none_or(|engine| dispatch::tray_delayed(engine, session))
        .into()
}

/// # Safety
/// Both state handles are live and exclusively accessed under the dispatch
/// gate. Target points to writable storage; no borrow survives this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_set_ascii_mode(
    engine: *const NativeEngine,
    registry: *mut SessionRegistry,
    id: IpcId,
    enabled: c_int,
    target: *mut IpcId,
) -> c_int {
    if target.is_null() {
        return 0;
    }
    // SAFETY: the dispatch gate guarantees exclusive, nonoverlapping
    // state access for this call.
    let (Some(engine), Some(registry)) = (unsafe { (engine.as_ref(), registry.as_mut()) }) else {
        return 0;
    };
    let plan = dispatch::dispatch(
        engine,
        registry,
        id,
        Command::SetOption(c"ascii_mode", enabled != 0),
    );
    // SAFETY: the caller supplies independent writable output; it need not
    // have been initialized by the caller.
    unsafe { target.write(plan.target()) };
    1
}
