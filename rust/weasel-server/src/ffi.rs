//! The temporary native presentation/handler boundary. Rust owns the
//! dispatch gate, protocol interpretation, acknowledgement and shutdown.
//! C++ callbacks only perform native/engine effects and append reply text.

mod startup;

use std::ffi::{c_int, c_void};
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::slice;

use weasel_ipc::{
    ReplyHeader,
    server::{self, Cancellation, ReplyWriter},
};
use windows_sys::Win32::Foundation::{ERROR_GEN_FAILURE, ERROR_INVALID_PARAMETER};

use crate::dispatch::{Dispatcher, InputPosition, Invocation, Operation};

#[repr(C)]
struct NativeRequest {
    parameter: u32,
    session_id: u32,
    keycode: u16,
    modifiers: u16,
    position: InputPosition,
    body: *const u8,
    body_len: usize,
    reply: *mut c_void,
}

type NativeCall = unsafe extern "C" fn(*mut c_void, *const NativeRequest, *mut u32) -> c_int;
type NativeEffect = unsafe extern "C" fn(*mut c_void) -> c_int;

#[repr(C)]
pub(crate) struct Callbacks {
    find_session: Option<NativeCall>,
    start_session: Option<NativeCall>,
    end_session: Option<NativeCall>,
    process_key: Option<NativeCall>,
    focus_in: Option<NativeCall>,
    focus_out: Option<NativeCall>,
    input_position: Option<NativeCall>,
    start_maintenance: Option<NativeCall>,
    end_maintenance: Option<NativeCall>,
    commit_composition: Option<NativeCall>,
    clear_composition: Option<NativeCall>,
    select_candidate: Option<NativeCall>,
    highlight_candidate: Option<NativeCall>,
    change_page: Option<NativeCall>,
    tray_command: Option<NativeCall>,
    shutdown: Option<NativeEffect>,
}

struct NativeHost<'a> {
    callbacks: &'a Callbacks,
    context: *mut c_void,
}

// SAFETY: the native caller retains the callback table and context until
// all pipe workers join. Calls sharing mutable engine/UI state execute
// under Dispatcher; shutdown only posts a message to the native host.
unsafe impl Sync for NativeHost<'_> {}

impl NativeHost<'_> {
    fn invoke(
        &self,
        invocation: Invocation,
        body: &[u8],
        reply: &mut ReplyWriter<'_>,
    ) -> io::Result<u32> {
        use Operation::*;
        let callbacks = self.callbacks;
        let call = match invocation.operation {
            FindSession => callbacks.find_session,
            StartSession => callbacks.start_session,
            EndSession => callbacks.end_session,
            ProcessKey => callbacks.process_key,
            FocusIn => callbacks.focus_in,
            FocusOut => callbacks.focus_out,
            InputPosition => callbacks.input_position,
            StartMaintenance => callbacks.start_maintenance,
            EndMaintenance => callbacks.end_maintenance,
            CommitComposition => callbacks.commit_composition,
            ClearComposition => callbacks.clear_composition,
            SelectCandidate => callbacks.select_candidate,
            HighlightCandidate => callbacks.highlight_candidate,
            ChangePage => callbacks.change_page,
            TrayCommand => callbacks.tray_command,
        }
        .ok_or(io::ErrorKind::InvalidInput)?;
        let request = NativeRequest {
            parameter: invocation.parameter,
            session_id: invocation.session_id,
            keycode: invocation.keycode,
            modifiers: invocation.modifiers,
            position: invocation.position,
            body: body.as_ptr(),
            body_len: body.len(),
            reply: std::ptr::from_mut(reply).cast(),
        };
        let mut value = 0;
        // SAFETY: scoped borrowed body/reply and writable return storage;
        // the native callback is synchronous and must not unwind.
        if unsafe { call(self.context, &request, &mut value) } == 0 {
            return Err(io::ErrorKind::Other.into());
        }
        Ok(value)
    }

    fn shutdown(&self) {
        if let Some(shutdown) = self.callbacks.shutdown {
            // SAFETY: context lives throughout the listener; this callback
            // only posts a shutdown message and cannot unwind.
            unsafe { shutdown(self.context) };
        }
    }
}

/// Return an owned dispatcher or null on panic.
#[unsafe(no_mangle)]
pub(crate) extern "C" fn weasel_server_dispatcher_create() -> *mut Dispatcher {
    catch_unwind(|| Box::into_raw(Box::new(Dispatcher::default()))).unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// Release exactly once, after every listener and window callback returns.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn weasel_server_dispatcher_free(dispatcher: *mut Dispatcher) {
    if !dispatcher.is_null() {
        // SAFETY: ownership is returned from the native RAII holder.
        drop(unsafe { Box::from_raw(dispatcher) });
    }
}

/// # Safety
/// The dispatcher and native context are live. Effect is synchronous and
/// non-unwinding; it must not re-enter the same dispatcher.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn weasel_server_try_effect(
    dispatcher: *const Dispatcher,
    effect: Option<NativeEffect>,
    context: *mut c_void,
) -> c_int {
    let (Some(dispatcher), Some(effect)) = (unsafe { dispatcher.as_ref() }, effect) else {
        return -1;
    };
    match catch_unwind(AssertUnwindSafe(|| {
        dispatcher.try_run(|| {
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
/// Dispatcher, stop, name, callbacks and context stay live until all pipe
/// workers are joined. Native callbacks are synchronous, non-unwinding
/// and may not retain any request storage or reply writer.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn weasel_server_listen(
    dispatcher: *const Dispatcher,
    name: *const u16,
    name_len: usize,
    stop: *const Cancellation,
    callbacks: *const Callbacks,
    context: *mut c_void,
) -> u32 {
    if name.is_null() || name_len > isize::MAX as usize / 2 {
        return ERROR_INVALID_PARAMETER;
    }
    // SAFETY: caller retains all three shared objects for this blocking call.
    let (Some(dispatcher), Some(stop), Some(callbacks)) = (
        unsafe { dispatcher.as_ref() },
        unsafe { stop.as_ref() },
        unsafe { callbacks.as_ref() },
    ) else {
        return ERROR_INVALID_PARAMETER;
    };
    let result = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller retains the UTF-16 name through the listener.
        let name = unsafe { slice::from_raw_parts(name, name_len) };
        let host = NativeHost { callbacks, context };
        server::listen(name, true, stop, |frame, reply| {
            dispatcher.handle(
                frame.header,
                reply,
                || stop.requested(),
                |invocation, reply| host.invoke(invocation, frame.body.as_bytes(), reply),
                |ack, reply| reply.send(ReplyHeader(ack)),
                || host.shutdown(),
            )
        })
    }));
    match result {
        Ok(Ok(())) => 0,
        Ok(Err(error)) => error
            .raw_os_error()
            .map_or(ERROR_GEN_FAILURE, |code| code as u32),
        Err(_) => ERROR_GEN_FAILURE,
    }
}
