//! Lifecycle bridge for the native server. No callback may re-enter the
//! independently borrowed runtime, registry, policy or presentation state.
use std::ffi::{c_int, c_void};
use std::ptr;

use super::{NativeEngine, config::WeaselConfig, presentation::Apply};
use crate::policy::Policy;
use crate::presentation::Presentation;
use crate::registry::SessionRegistry;
use crate::service::{self, ServiceState, StartupOptions};

#[repr(C)]
pub struct StartupView {
    deployer_running: c_int,
    resume_only: c_int,
    render: c_int,
    dark: c_int,
}

#[repr(C)]
pub struct StartResultView {
    state: ServiceState,
    attempted: c_int,
    style_loaded: c_int,
}

/// # Safety
/// Engine, sessions, policy and presentation are separate unique live owners.
/// Options and writable output remain valid. The optional renderer may read
/// the borrowed configuration within each invocation, but must not unwind,
/// retain it, or re-enter any of these four owners.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_service_initialize(
    engine: *mut NativeEngine,
    sessions: *mut SessionRegistry,
    policy: *mut Policy,
    presentation: *mut Presentation,
    options: *const StartupView,
    output: *mut StartResultView,
    user: *mut c_void,
    apply: Option<Apply>,
) -> c_int {
    if output.is_null() {
        return 0;
    }
    // SAFETY: the caller exclusively retains all independent handles.
    let (Some(engine), Some(sessions), Some(policy), Some(presentation), Some(options)) = (
        unsafe { engine.as_mut() },
        unsafe { sessions.as_mut() },
        unsafe { policy.as_mut() },
        unsafe { presentation.as_mut() },
        unsafe { options.as_ref() },
    ) else {
        return 0;
    };
    let result = service::initialize(
        engine,
        sessions,
        policy,
        presentation,
        StartupOptions {
            deployer_running: options.deployer_running != 0,
            resume_only: options.resume_only != 0,
            render: options.render != 0 && apply.is_some(),
            dark: options.dark != 0,
        },
        |config, layer, name| {
            let view = WeaselConfig::borrowed(config);
            // SAFETY: the callback borrows the view/name only for this call.
            apply.is_some_and(|apply| unsafe {
                apply(user, ptr::from_ref(&view).cast(), layer, name.as_ptr()) != 0
            })
        },
    );
    // SAFETY: caller provides writable result storage.
    unsafe {
        output.write(StartResultView {
            state: result.state,
            attempted: result.attempted.into(),
            style_loaded: result.style_loaded.into(),
        })
    };
    1
}

/// # Safety
/// Both handles must be live and exclusively accessible. No outstanding config
/// or snapshot may borrow the runtime when it is stopped.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_service_stop(
    engine: *mut NativeEngine,
    sessions: *mut SessionRegistry,
) -> ServiceState {
    // SAFETY: the caller serializes lifecycle changes.
    match unsafe { (engine.as_mut(), sessions.as_mut()) } {
        (Some(engine), Some(sessions)) => service::stop(engine, sessions),
        _ => ServiceState::Failed,
    }
}

/// # Safety
/// Engine is live, and the caller serializes access to it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_service_state(engine: *const NativeEngine) -> ServiceState {
    // SAFETY: the native owner retains the engine during the read.
    unsafe { engine.as_ref() }.map_or(ServiceState::Failed, NativeEngine::service_state)
}
