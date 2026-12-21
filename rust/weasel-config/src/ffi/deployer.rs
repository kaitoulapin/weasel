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
    // SAFETY: propagate this entry point's synchronous pointer contract.
    unsafe {
        dispatch(settings, context, write, |settings| {
            let names = deployer::user_dictionaries(settings).map_err(|error| error.to_string())?;
            if names.is_empty() {
                // Preserve the CLI's failure status for an empty native list.
                return Err("Failed to enumerate user dictionaries.".into());
            }
            Ok(names)
        })
    }
}

// Both host inputs are borrowed for this call only.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_deployer_backup_user_dictionary(
    settings: *const RawSettings,
    name: *const c_char,
    context: *mut c_void,
    write: Option<Write>,
) -> c_int {
    // SAFETY: the host guarantees the settings and the terminated dictionary
    // name live through the call, and the callback cannot unwind.
    unsafe {
        dispatch(settings, context, write, |settings| {
            if name.is_null() {
                return Err("missing dictionary name".into());
            }
            let name = CStr::from_ptr(name)
                .to_str()
                .map_err(|error| error.to_string())?;
            deployer::backup_user_dictionary(settings, name)
                .map(|path| vec![path.to_string_lossy().into_owned()])
                .map_err(|error| error.to_string())
        })
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_deployer_transfer_user_dictionary(
    settings: *const RawSettings,
    operation: c_int,
    name: *const c_char,
    file: *const c_char,
    context: *mut c_void,
    write: Option<Write>,
) -> c_int {
    // SAFETY: settings and the non-null path/name are host-owned and live
    // through this synchronous call. The callback must not unwind.
    unsafe {
        dispatch(settings, context, write, |settings| {
            let text = |ptr: *const c_char, label| {
                if ptr.is_null() {
                    return Err(format!("missing {label}"));
                }
                CStr::from_ptr(ptr)
                    .to_str()
                    .map_err(|error| error.to_string())
            };
            let file = text(file, "dictionary path")?;
            let transfer = match operation {
                0 => deployer::Transfer::Restore(file),
                1 => deployer::Transfer::Export {
                    name: text(name, "dictionary name")?,
                    file,
                },
                2 => deployer::Transfer::Import {
                    name: text(name, "dictionary name")?,
                    file,
                },
                _ => return Err("unknown dictionary transfer operation".into()),
            };
            let count =
                deployer::transfer(settings, transfer).map_err(|error| error.to_string())?;
            // Restore has no stdout; import/export each print exactly one count.
            Ok(count.into_iter().map(|count| count.to_string()).collect())
        })
    }
}

type PrepareWorkspace = unsafe extern "C" fn(*mut c_void) -> c_int;

// The host prepares any installation UI and acquires maintenance after the
// runtime is initialized. The host retains and releases its maintenance guard.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_deployer_update_workspace(
    settings: *const RawSettings,
    context: *mut c_void,
    prepare: Option<PrepareWorkspace>,
    write: Option<Write>,
) -> c_int {
    // SAFETY: this entry point forwards the synchronous host contract.
    unsafe {
        with_maintenance(settings, context, prepare, write, |runtime| {
            deployer::deploy_workspace(runtime).map_err(|error| error.to_string())
        })
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_deployer_sync_user_data(
    settings: *const RawSettings,
    context: *mut c_void,
    prepare: Option<PrepareWorkspace>,
    write: Option<Write>,
) -> c_int {
    // SAFETY: this entry point forwards the synchronous host contract.
    unsafe {
        with_maintenance(settings, context, prepare, write, |runtime| {
            if deployer::sync_user_data(runtime).map_err(|error| error.to_string())? {
                Ok(())
            } else {
                Err("Could not start user data synchronization.".into())
            }
        })
    }
}

unsafe fn with_maintenance(
    settings: *const RawSettings,
    context: *mut c_void,
    prepare: Option<PrepareWorkspace>,
    write: Option<Write>,
    task: impl FnOnce(&mut rime_api::Deployer) -> Result<(), String> + std::panic::UnwindSafe,
) -> c_int {
    let Some(prepare) = prepare else {
        return 1;
    };
    // SAFETY: the host's context and callbacks are valid for this synchronous
    // call. Preparation does not take ownership of the initialized runtime.
    unsafe {
        dispatch(settings, context, write, |settings| {
            let mut runtime = deployer::open(settings).map_err(|error| error.to_string())?;
            if prepare(context) == 0 {
                return Err("Deployer maintenance preparation failed.".into());
            }
            task(&mut runtime)?;
            Ok(Vec::new())
        })
    }
}

unsafe fn dispatch(
    settings: *const RawSettings,
    context: *mut c_void,
    write: Option<Write>,
    operation: impl FnOnce(Settings<'_>) -> Result<Vec<String>, String> + std::panic::UnwindSafe,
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
            operation(Settings {
                shared_data_dir: string(raw.shared_data_dir)?,
                user_data_dir: string(raw.user_data_dir)?,
                log_dir: string(raw.log_dir)?,
                distribution_name: string(raw.distribution_name)?,
                distribution_code_name: string(raw.distribution_code_name)?,
                distribution_version: string(raw.distribution_version)?,
                app_name: string(raw.app_name)?,
            })
        })();
        match result {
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
