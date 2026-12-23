//! Synchronous native style/presentation adapters.
use std::ffi::{CStr, c_char, c_int, c_void};
use std::ptr;

use rime_api::Config;

use super::{
    NativeEngine,
    snapshot::{StatusView, status_view},
};
use crate::policy::{Notice, Policy};
use crate::presentation::{
    Presentation, SchemaChange,
    theme::{self, Icon, Layer},
};
use crate::registry::{IpcId, SessionRegistry};

#[repr(C)]
pub struct NoticeView {
    notice: Notice,
    show: c_int,
    timeout: c_int,
    label: *const c_char,
}

type NativeConfig = Config<'static>;
pub(super) type Apply =
    unsafe extern "C" fn(*mut c_void, *const NativeConfig, Layer, *const c_char) -> c_int;
type ApplyIcon = unsafe extern "C" fn(*mut c_void, Icon, *const c_char) -> c_int;

fn schema_name(schema: *const c_char) -> *const c_char {
    if schema.is_null() {
        c"".as_ptr()
    } else {
        schema
    }
}

#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub extern "C" fn weasel_presentation_new() -> *mut Presentation {
    Box::into_raw(Box::new(Presentation::default()))
}

/// # Safety
/// A non-null state must be owned and released exactly once.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_presentation_free(state: *mut Presentation) {
    if !state.is_null() {
        // SAFETY: native RAII owner returns this allocation.
        drop(unsafe { Box::from_raw(state) });
    }
}

/// # Safety
/// State is uniquely accessible; config is a live borrowed API handle.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_presentation_configure(
    state: *mut Presentation,
    config: *const NativeConfig,
) {
    // SAFETY: caller retains both independent handles for the call.
    if let (Some(state), Some(config)) = unsafe { (state.as_mut(), config.as_ref()) } {
        state.configure(config);
    }
}

/// # Safety
/// State is uniquely accessible and schema is null or NUL-terminated.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_presentation_remember_schema(
    state: *mut Presentation,
    schema: *const c_char,
) {
    // SAFETY: caller retains state and string.
    if let Some(state) = unsafe { state.as_mut() } {
        state.remember_schema(unsafe { CStr::from_ptr(schema_name(schema)) });
    }
}

/// # Safety
/// State and registry are independently and uniquely accessible; schema is
/// null or NUL-terminated.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_presentation_observe_schema(
    state: *mut Presentation,
    registry: *mut SessionRegistry,
    id: IpcId,
    schema: *const c_char,
) -> SchemaChange {
    // SAFETY: caller serializes access to separate owners and retains schema.
    let (Some(state), Some(registry)) = (unsafe { state.as_mut() }, unsafe { registry.as_mut() })
    else {
        return SchemaChange::Unchanged;
    };
    state.observe_schema(registry, id, unsafe { CStr::from_ptr(schema_name(schema)) })
}

/// # Safety
/// State and policy remain live throughout the synchronous call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_presentation_schema_timeout(
    state: *const Presentation,
    policy: *const Policy,
) -> c_int {
    // SAFETY: both handles are retained by the caller.
    match unsafe { (state.as_ref(), policy.as_ref()) } {
        (Some(state), Some(policy)) => state.schema_timeout(policy),
        _ => 0,
    }
}

/// # Safety
/// State remains live throughout the synchronous call.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_presentation_notification_time(
    state: *const Presentation,
) -> c_int {
    // SAFETY: caller retains state.
    unsafe { state.as_ref() }.map_or(0, Presentation::notification_time)
}

/// # Safety
/// State is uniquely accessible and config remains live. Callback arguments
/// are borrowed only during each invocation. Callbacks must neither unwind
/// nor re-enter this presentation state.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_presentation_base(
    state: *mut Presentation,
    config: *const NativeConfig,
    dark: c_int,
    user: *mut c_void,
    apply: Option<Apply>,
) {
    // SAFETY: caller retains state, config, and callback context.
    let (Some(state), Some(config), Some(apply)) =
        (unsafe { state.as_mut() }, unsafe { config.as_ref() }, apply)
    else {
        return;
    };
    state.dark = dark != 0;
    theme::base(config, state.dark, |config, layer, name| {
        // SAFETY: borrowed config and name are valid during the callback;
        // erasing the lifetime does not transfer ownership.
        unsafe { apply(user, ptr::from_ref(config).cast(), layer, name.as_ptr()) != 0 }
    });
}

/// # Safety
/// State and engine remain live, schema is null or NUL-terminated. Callbacks
/// may read the borrowed config but must not retain/free it, unwind, finalize
/// the engine, or mutate the presentation state.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_presentation_schema(
    state: *const Presentation,
    engine: *const NativeEngine,
    schema: *const c_char,
    user: *mut c_void,
    apply: Option<Apply>,
    icon: Option<ApplyIcon>,
) {
    // SAFETY: caller retains independent handles and callbacks.
    let (Some(state), Some(engine), Some(apply), Some(icon)) = (
        unsafe { state.as_ref() },
        unsafe { engine.as_ref() },
        apply,
        icon,
    ) else {
        return;
    };
    theme::schema(
        engine,
        unsafe { CStr::from_ptr(schema_name(schema)) },
        state.dark,
        |config, layer, name| {
            // SAFETY: callback borrows the configuration and string only.
            unsafe { apply(user, ptr::from_ref(config).cast(), layer, name.as_ptr()) != 0 }
        },
        |kind, name| {
            // SAFETY: name stays live for the callback (null means absent).
            unsafe { icon(user, kind, name.map_or(ptr::null(), CStr::as_ptr)) != 0 }
        },
    );
}

/// Drain the native notification queue and plan the presentation in one call.
///
/// # Safety
/// All handles and callback context must remain live, the visitor may not
/// unwind or retain the label, and the engine must not be finalized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_presentation_visit_notice(
    state: *const Presentation,
    policy: *const Policy,
    engine: *const NativeEngine,
    adding: c_int,
    counting: c_int,
    user: *mut c_void,
    visitor: Option<unsafe extern "C" fn(*mut c_void, *const NoticeView)>,
) -> c_int {
    // SAFETY: native dispatch retains all independent handles.
    let (Some(state), Some(policy), Some(engine), Some(visit)) = (
        unsafe { state.as_ref() },
        unsafe { policy.as_ref() },
        unsafe { engine.as_ref() },
        visitor,
    ) else {
        return 0;
    };
    let Some(message) = engine.take_notification() else {
        return 0;
    };
    let (notice, show, timeout) = state.notice(policy, &message, adding != 0, counting != 0);
    let view = NoticeView {
        notice,
        show: show.into(),
        timeout,
        label: message.label.as_ptr(),
    };
    // SAFETY: message and view are live for this synchronous callback.
    unsafe { visit(user, &view) };
    1
}

/// Resolve the current status and schema transition before calling the native
/// window. The presentation and registry borrows end before the callback.
///
/// # Safety
/// Engine, registry and presentation must remain live. The latter two must
/// be uniquely accessible outside the callback. The callback may use them
/// again but must not finalize the runtime, retain the status or unwind.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_presentation_visit_status(
    state: *mut Presentation,
    registry: *mut SessionRegistry,
    engine: *const NativeEngine,
    ipc_id: IpcId,
    session: rime_api::SessionId,
    user: *mut c_void,
    visitor: Option<unsafe extern "C" fn(*mut c_void, *const StatusView, SchemaChange)>,
) -> c_int {
    // SAFETY: caller retains engine and callback.
    let (Some(engine), Some(visit)) = (unsafe { engine.as_ref() }, visitor) else {
        return 0;
    };
    let Some(status) = engine.status(session) else {
        return 0;
    };
    let change = {
        // SAFETY: independent owners are exclusive until this block ends.
        let (Some(state), Some(registry)) =
            (unsafe { state.as_mut() }, unsafe { registry.as_mut() })
        else {
            return 0;
        };
        let name = status.schema_id_view().map_or(c"", |name| name.as_c_str());
        state.observe_schema(registry, ipc_id, name)
    };
    let view = status_view(&status);
    // SAFETY: status is live; no mutable owner borrow survives this callback.
    unsafe { visit(user, &view, change) };
    1
}

/// Refresh a native session's style using a single status snapshot. This
/// handles both new-session initialization and system-theme changes.
///
/// # Safety
/// Handles remain live and are independently accessible. The native callback
/// may re-enter the registry or presentation only while no Rust mutable
/// borrow is outstanding, must not finalize the engine or retain the schema
/// pointer, and must not unwind.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_presentation_session_style(
    state: *mut Presentation,
    registry: *mut SessionRegistry,
    engine: *const NativeEngine,
    id: IpcId,
    created: c_int,
    user: *mut c_void,
    apply: Option<unsafe extern "C" fn(*mut c_void, rime_api::SessionId, *const c_char) -> c_int>,
) -> c_int {
    // SAFETY: independent registry borrow is scoped to lookup.
    let (Some(engine), Some(apply), Some(session)) = (
        unsafe { engine.as_ref() },
        apply,
        unsafe { registry.as_ref() }.map(|r| r.lookup(id)),
    ) else {
        return 0;
    };
    if state.is_null() {
        return 0;
    }
    let Some(status) = engine.status(session) else {
        return 0;
    };
    let schema = status.schema_id_view();
    if created != 0 {
        // SAFETY: the mutable presentation borrow ends before native rendering.
        unsafe { &mut *state }.remember_schema(schema.map_or(c"", |name| name.as_c_str()));
    }
    let schema = schema.map_or(ptr::null(), |name| name.as_ptr());
    // SAFETY: status remains alive, and no mutable registry/state borrow is held.
    if unsafe { apply(user, session, schema) } == 0 {
        return 0;
    }
    // SAFETY: rendering has returned; the registry is exclusive again.
    Presentation::session_style_finished(unsafe { &mut *registry }, id, status.is_ascii_mode);
    1
}
