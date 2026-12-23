//! Narrow native entry point and ownership boundary for startup.

use crate::startup::{
    Next,
    windows::{self, InstanceGuard},
};
use std::{panic::catch_unwind, ptr, slice};
use windows_sys::Win32::Foundation::{ERROR_GEN_FAILURE, ERROR_INVALID_PARAMETER};

/// # Safety
/// A non-null command line must remain readable for len UTF-16 code units.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn weasel_server_startup(
    command_line: *const u16,
    len: usize,
    ascii_enable: u32,
    ascii_disable: u32,
) -> Next {
    if command_line.is_null() || len > isize::MAX as usize / 2 {
        return Next::Failed;
    }
    catch_unwind(|| {
        // SAFETY: caller retains the buffer for the duration of startup.
        let command_line = unsafe { slice::from_raw_parts(command_line, len) };
        windows::run(command_line, ascii_enable, ascii_disable)
    })
    .unwrap_or(Next::Failed)
}

/// # Safety
/// error points to writable u32 storage.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn weasel_server_instance_acquire(
    error: *mut u32,
) -> *mut InstanceGuard {
    if error.is_null() {
        return ptr::null_mut();
    }
    let result = catch_unwind(InstanceGuard::current_user);
    let (instance, status) = match result {
        Ok(Ok(guard)) => (Box::into_raw(Box::new(guard)), 0),
        Ok(Err(error)) => (
            ptr::null_mut(),
            error
                .raw_os_error()
                .map_or(ERROR_INVALID_PARAMETER, |e| e as u32),
        ),
        Err(_) => (ptr::null_mut(), ERROR_GEN_FAILURE),
    };
    // SAFETY: caller supplies writable status storage.
    unsafe { *error = status };
    instance
}

/// # Safety
/// Return the owned guard exactly once after the native server has finalized.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn weasel_server_instance_free(instance: *mut InstanceGuard) {
    if !instance.is_null() {
        // SAFETY: the native RAII owner transfers the original allocation.
        drop(unsafe { Box::from_raw(instance) });
    }
}
