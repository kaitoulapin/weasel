//! Narrow native host boundary. Runtime owns all listener state and joins.

use std::{
    ffi::{c_int, c_void},
    io,
    panic::{AssertUnwindSafe, catch_unwind},
    ptr, slice,
};
use windows_sys::Win32::Foundation::{ERROR_GEN_FAILURE, ERROR_INVALID_PARAMETER};

use super::{Callbacks, EngineView, NativeEffect, NativeHost, ServerOptions};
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

// The stable allocation is owned exclusively by Runtime, and is only
// accessed under the dispatch gate (or before start / after stop).
#[cfg(feature = "native-engine")]
fn engine_view(runtime: &Runtime) -> EngineView {
    let Some(owner) = &runtime.engine else {
        return EngineView::EMPTY;
    };
    let state = owner.get();
    // SAFETY: obtain disjoint raw field addresses without forming references.
    // UnsafeCell permits native presentation to reborrow the fields only
    // after the corresponding Rust operation has returned.
    unsafe {
        EngineView {
            engine: ptr::addr_of_mut!((*state).engine).cast(),
            registry: ptr::addr_of_mut!((*state).registry).cast(),
            policy: ptr::addr_of_mut!((*state).policy).cast(),
            presentation: ptr::addr_of_mut!((*state).presentation).cast(),
        }
    }
}

/// # Safety
/// Called once, before any listener or other access to Runtime. Traits are
/// copied synchronously. Returned pointers are borrowed until runtime_free.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn weasel_server_prepare_engine(
    runtime: *mut Runtime,
    traits: *const c_void,
    pid: u32,
) -> EngineView {
    #[cfg(feature = "native-engine")]
    {
        use std::cell::UnsafeCell;
        use weasel_engine::{EngineState, RuntimeTraitsView};
        // SAFETY: preparation precedes all other access to the native-owned runtime.
        let Some(runtime) = (unsafe { runtime.as_mut() }) else {
            return EngineView::EMPTY;
        };
        if runtime.engine.is_some() {
            return EngineView::EMPTY;
        }
        catch_unwind(AssertUnwindSafe(|| {
            // SAFETY: the caller supplies a valid traits view and its strings.
            let Some(traits) = (unsafe { RuntimeTraitsView::copy_traits(traits.cast()) }) else {
                return EngineView::EMPTY;
            };
            let Ok(state) = EngineState::prepare(traits, pid) else {
                return EngineView::EMPTY;
            };
            runtime.engine = Some(Box::new(UnsafeCell::new(state)));
            engine_view(runtime)
        }))
        .unwrap_or(EngineView::EMPTY)
    }
    #[cfg(not(feature = "native-engine"))]
    {
        let _ = (runtime, traits, pid);
        EngineView::EMPTY
    }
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
    // SAFETY: the host retains the runtime for this synchronous effect.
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
/// Engine state is owned by Runtime; native presentation borrows its view
/// only under the dispatch gate after startup.
/// Requests and reply writers cannot be retained by native callbacks.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn weasel_server_start(
    runtime: *const Runtime,
    name: *const u16,
    name_len: usize,
    callbacks: *const Callbacks,
    options: ServerOptions,
    context: *mut c_void,
) -> u32 {
    if name.is_null() || name_len > isize::MAX as usize / 2 {
        return ERROR_INVALID_PARAMETER;
    }
    // SAFETY: both the runtime and the native callback table are borrowed
    // during startup; the table is copied before the call returns.
    let (Some(runtime), Some(callbacks)) = (unsafe { (runtime.as_ref(), callbacks.as_ref()) })
    else {
        return ERROR_INVALID_PARAMETER;
    };
    #[cfg(feature = "native-engine")]
    let (Some(binding), Some(ui), Some(options)) = (
        super::engine::EngineBinding::from_view(engine_view(runtime)),
        callbacks.ui.validated(),
        options.validated(),
    ) else {
        return ERROR_INVALID_PARAMETER;
    };
    #[cfg(not(feature = "native-engine"))]
    let _ = options;
    status(|| {
        // SAFETY: the caller retains the name for this call only.
        let name = unsafe { slice::from_raw_parts(name, name_len) }.to_vec();
        let host = NativeHost {
            request: callbacks.request,
            shutdown: callbacks.shutdown,
            listener_failed: callbacks.listener_failed,
            context,
            #[cfg(feature = "native-engine")]
            ui,
            #[cfg(feature = "native-engine")]
            binding,
            #[cfg(feature = "native-engine")]
            options,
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
    // SAFETY: the native owner remains live until all callbacks have joined.
    let Some(runtime) = (unsafe { runtime.as_ref() }) else {
        return ERROR_INVALID_PARAMETER;
    };
    status(|| runtime.stop())
}
