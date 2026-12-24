//! Ownership of the process-wide librime runtime for the native frontend.
use rime_api::Traits;
use std::ffi::{CStr, c_char};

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
