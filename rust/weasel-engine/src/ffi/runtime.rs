//! Ownership of the process-wide librime runtime for the native frontend.
use std::ffi::{CStr, c_char};
#[cfg(feature = "native-test-api")]
use std::ffi::{c_int, c_void};
#[cfg(feature = "native-test-api")]
use std::ptr;

#[cfg(feature = "native-test-api")]
use rime_api::MaintenanceOutcome;
use rime_api::Traits;

#[cfg(feature = "native-test-api")]
use super::NativeEngine;

/// The native frontend resolves Windows paths and product metadata, then
/// transfers a copied set of traits to Rust. All pointers are optional.
#[repr(C)]
pub struct RuntimeTraitsView {
    shared_data_dir: *const c_char,
    user_data_dir: *const c_char,
    prebuilt_data_dir: *const c_char,
    distribution_name: *const c_char,
    distribution_code_name: *const c_char,
    distribution_version: *const c_char,
    app_name: *const c_char,
    log_dir: *const c_char,
}

/// # Safety
/// View and its non-null NUL-terminated UTF-8 strings must remain valid
/// for this call. The result is an owning engine handle.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_prepare(
    view: *const RuntimeTraitsView,
) -> *mut NativeEngine {
    // SAFETY: caller retains the view and its strings throughout this call.
    unsafe { RuntimeTraitsView::copy_traits(view) }
        .and_then(|traits| NativeEngine::prepare(traits).ok())
        .map(|engine| Box::into_raw(Box::new(engine)))
        .unwrap_or(ptr::null_mut())
}

impl RuntimeTraitsView {
    /// # Safety
    /// All non-null pointers must point to live NUL-terminated UTF-8 strings.
    pub unsafe fn copy_traits(view: *const Self) -> Option<Traits> {
        // SAFETY: the caller retains the view and strings.
        let view = unsafe { view.as_ref() }?;
        let mut traits = Traits::new();
        macro_rules! copy_field {
            ($field:ident, $setter:ident) => {
                if !view.$field.is_null() {
                    // SAFETY: the view contract guarantees a live C string.
                    let text = unsafe { CStr::from_ptr(view.$field) }.to_str().ok()?;
                    traits.$setter(text).ok()?;
                }
            };
        }
        copy_field!(shared_data_dir, set_shared_data_dir);
        copy_field!(user_data_dir, set_user_data_dir);
        copy_field!(prebuilt_data_dir, set_prebuilt_data_dir);
        copy_field!(distribution_name, set_distribution_name);
        copy_field!(distribution_code_name, set_distribution_code_name);
        copy_field!(distribution_version, set_distribution_version);
        copy_field!(app_name, set_app_name);
        copy_field!(log_dir, set_log_dir);
        Some(traits)
    }
}

/// Starts or resumes the service, checking for workspace modifications.
/// Returns -1 for an invalid/unowned runtime, 0 if maintenance did not
/// start, or 1 if maintenance started and its worker has joined.
///
/// # Safety
/// Handle must be live, uniquely accessible, and have no outstanding
/// configuration or snapshot borrows.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_start(engine: *mut NativeEngine) -> c_int {
    // SAFETY: caller exclusively owns the engine during the transition.
    let Some(engine) = (unsafe { engine.as_mut() }) else {
        return -1;
    };
    match engine.start() {
        Ok(MaintenanceOutcome::NotStarted) => 0,
        Ok(MaintenanceOutcome::Completed(_)) => 1,
        Err(_) => -1,
    }
}

/// # Safety
/// Handle must be valid and exclusively accessible, with no outstanding
/// native snapshot or configuration borrows.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_stop(engine: *mut NativeEngine) {
    // SAFETY: caller guarantees that no other call is in progress.
    if let Some(engine) = unsafe { engine.as_mut() } {
        engine.stop();
    }
}

#[cfg(feature = "native-test-api")]
#[repr(C)]
pub struct NotificationView {
    kind: *const c_char,
    value: *const c_char,
    label: *const c_char,
    option_name: *const c_char,
}

/// Drains the native event queue and presents the most recent UI notification.
/// Labels are captured at emission and no native or Rust mutex is held while
/// calling the frontend visitor.
///
/// # Safety
/// Engine and visitor must be valid during the call. The visitor must
/// not unwind, and its borrowed strings must not escape the callback.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_visit_notification(
    engine: *const NativeEngine,
    _id: rime_api::SessionId,
    user: *mut c_void,
    visitor: Option<unsafe extern "C" fn(*mut c_void, *const NotificationView)>,
) -> c_int {
    // SAFETY: caller retains the live handle and visitor.
    let (Some(engine), Some(visit)) = (unsafe { engine.as_ref() }, visitor) else {
        return 0;
    };
    let Some(message) = engine.take_notification() else {
        return 0;
    };
    let view = NotificationView {
        kind: message.kind.as_ptr(),
        value: message.value.as_ptr(),
        label: message.label.as_ptr(),
        option_name: message.option_name.as_ptr(),
    };
    // SAFETY: message owns all four strings for the synchronous call.
    unsafe { visit(user, &view) };
    1
}
