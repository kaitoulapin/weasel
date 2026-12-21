use std::ffi::{CStr, c_char, c_int, c_void};
use std::panic::catch_unwind;

use crate::deployer::{self, Settings};

#[repr(C)]
pub struct RawSettings {
    shared_data_dir: *const c_char,
    user_data_dir: *const c_char,
    log_dir: *const c_char,
    distribution_name: *const c_char,
    distribution_code_name: *const c_char,
    distribution_version: *const c_char,
    app_name: *const c_char,
}

type Write = unsafe extern "C" fn(*mut c_void, c_int, *const c_char, usize) -> c_int;

// The host owns settings and context. A synchronous write borrows UTF-8
// bytes only until it returns; callbacks must not unwind across this boundary.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_deployer_list_user_dictionaries(
    settings: *const RawSettings,
    context: *mut c_void,
    write: Option<Write>,
) -> c_int {
    let Some(write) = write else {
        return 1;
    };
    let emit = |kind, message: &str| {
        // SAFETY: the host supplied this callback/context for this synchronous
        // call. The string is readable for its exact byte length.
        unsafe { write(context, kind, message.as_ptr().cast(), message.len()) != 0 }
    };
    catch_unwind(|| {
        let result = (|| -> Result<Vec<String>, String> {
            // SAFETY: the host owns settings throughout this synchronous call.
            let raw = unsafe { settings.as_ref() }.ok_or("missing deployer settings")?;
            let string = |ptr: *const c_char| {
                if ptr.is_null() {
                    return Err("missing deployer setting".into());
                }
                // SAFETY: settings point to host-owned terminated UTF-8 inputs
                // whose storage stays live throughout this call.
                unsafe { CStr::from_ptr(ptr) }
                    .to_str()
                    .map_err(|error| error.to_string())
            };
            deployer::user_dictionaries(Settings {
                shared_data_dir: string(raw.shared_data_dir)?,
                user_data_dir: string(raw.user_data_dir)?,
                log_dir: string(raw.log_dir)?,
                distribution_name: string(raw.distribution_name)?,
                distribution_code_name: string(raw.distribution_code_name)?,
                distribution_version: string(raw.distribution_version)?,
                app_name: string(raw.app_name)?,
            })
            .map_err(|error| error.to_string())
        })();
        match result {
            Ok(names) if names.is_empty() => {
                // Preserve the native CLI's failure status for an empty list.
                emit(1, "Failed to enumerate user dictionaries.");
                1
            }
            Ok(names) => {
                for name in &names {
                    if !emit(0, name) {
                        return 1;
                    }
                }
                0
            }
            Err(error) => {
                emit(1, &error);
                1
            }
        }
    })
    .unwrap_or(1)
}
