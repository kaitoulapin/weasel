//! Narrow native host boundary. Runtime owns all listener state and joins.

use std::{
    ffi::{c_int, c_void},
    io,
    panic::{AssertUnwindSafe, catch_unwind},
    ptr, slice,
};
use windows_sys::Win32::Foundation::{ERROR_GEN_FAILURE, ERROR_INVALID_PARAMETER};

use super::{Callbacks, EngineBinding, NativeEffect, NativeHost};
use crate::runtime::Runtime;

fn status(run: impl FnOnce() -> io::Result<()>) -> u32 {
    match catch_unwind(AssertUnwindSafe(run)) {
        Ok(Ok(())) => 0,
        Ok(Err(error)) => error
            .raw_os_error()
            .map_or(ERROR_GEN_FAILURE, |code| code as u32),
        Err(_) => ERROR_GEN_FAILURE,
    }
}

#[unsafe(no_mangle)]
pub(crate) extern "C" fn weasel_server_runtime_create() -> *mut Runtime {
    catch_unwind(|| Box::into_raw(Box::new(Runtime::default()))).unwrap_or(ptr::null_mut())
}

/// # Safety
/// Release exactly once, after the native host stops all callbacks and
/// returns from any re-entrant runtime access.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn weasel_server_runtime_free(runtime: *mut Runtime) {
    if !runtime.is_null() {
        // SAFETY: ownership is returned from the native RAII holder.
        drop(unsafe { Box::from_raw(runtime) });
    }
}

/// # Safety
/// Runtime and native context are live. Effect is synchronous and
/// non-unwinding; it must not re-enter the same dispatcher.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn weasel_server_try_effect(
    runtime: *const Runtime,
    effect: Option<NativeEffect>,
    context: *mut c_void,
) -> c_int {
    let (Some(runtime), Some(effect)) = (unsafe { runtime.as_ref() }, effect) else {
        return -1;
    };
    match catch_unwind(AssertUnwindSafe(|| {
        runtime.dispatcher().try_run(|| {
            // SAFETY: the caller's native context lives through this invocation.
            unsafe { effect(context) != 0 }
        })
    })) {
        Ok(None) => 0,
        Ok(Some(true)) => 1,
        Ok(Some(false)) | Err(_) => -1,
    }
}

/// # Safety
/// Runtime, name and callbacks remain live during this call. The name and
/// callback table are copied; the native context must remain live and safe
/// for synchronous, non-unwinding callbacks until weasel_server_stop returns.
/// The optional engine/registry handles are also borrowed until stop and may
/// only be accessed under the runtime dispatch gate after startup.
/// Requests and reply writers cannot be retained by native callbacks.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn weasel_server_start(
    runtime: *const Runtime,
    name: *const u16,
    name_len: usize,
    callbacks: *const Callbacks,
    binding: EngineBinding,
    context: *mut c_void,
) -> u32 {
    if name.is_null() || name_len > isize::MAX as usize / 2 {
        return ERROR_INVALID_PARAMETER;
    }
    let (Some(runtime), Some(callbacks)) =
        (unsafe { runtime.as_ref() }, unsafe { callbacks.as_ref() })
    else {
        return ERROR_INVALID_PARAMETER;
    };
    if !binding.valid(callbacks) {
        return ERROR_INVALID_PARAMETER;
    }
    status(|| {
        // SAFETY: the caller retains the name for this call only.
        let name = unsafe { slice::from_raw_parts(name, name_len) }.to_vec();
        let host = NativeHost {
            callbacks: *callbacks,
            context,
            #[cfg(feature = "native-engine")]
            binding,
        };
        runtime.start(move |dispatcher, stop| {
            let error = status(|| host.listen(dispatcher, &name, stop));
            if error != 0 {
                host.failure(error);
            }
        })
    })
}

/// # Safety
/// The runtime remains live during the entire call, including re-entrant
/// native sent-message callbacks. Call on the native window thread, before
/// releasing the context. Repeated calls after a stop are harmless.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn weasel_server_stop(runtime: *const Runtime) -> u32 {
    let Some(runtime) = (unsafe { runtime.as_ref() }) else {
        return ERROR_INVALID_PARAMETER;
    };
    status(|| runtime.stop())
}
