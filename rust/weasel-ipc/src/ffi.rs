//! Synchronous native transport adapter. Neither the request view nor reply
//! writer is retained beyond the callback. Exceptions are caught in C++.

use std::ffi::{c_int, c_void};
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::slice;

use windows_sys::Win32::Foundation::{ERROR_GEN_FAILURE, ERROR_INVALID_PARAMETER};

use crate::{
    ReplyHeader, RequestFrame,
    server::{self, Cancellation, ReplyWriter},
};

type Handler = unsafe extern "C" fn(
    context: *const c_void,
    command: u32,
    parameter: u32,
    session_id: u32,
    body: *const u8,
    body_len: usize,
    reply: *mut c_void,
) -> c_int;

struct Callback {
    context: *const c_void,
    handler: Handler,
}

// SAFETY: the native caller guarantees that the handler and its borrowed
// context are live and safe for concurrent synchronous callback invocations.
// The listener joins all workers before returning.
unsafe impl Sync for Callback {}

impl Callback {
    fn invoke(&self, frame: RequestFrame<'_>, reply: &mut ReplyWriter<'_>) -> io::Result<()> {
        if frame.header.command().is_none() {
            // Preserve the legacy default switch case without constructing
            // a C++ enum object from an arbitrary untrusted DWORD.
            return reply.send(ReplyHeader(0));
        }
        let body = frame.body.as_bytes();
        // SAFETY: the callback contract is synchronous and non-unwinding.
        // The frame and exclusive reply writer live through this invocation.
        let ok = unsafe {
            (self.handler)(
                self.context,
                frame.header.command_id,
                frame.header.parameter,
                frame.header.session_id,
                body.as_ptr(),
                body.len(),
                std::ptr::from_mut(reply).cast(),
            )
        };
        if ok == 0 {
            Err(io::ErrorKind::BrokenPipe.into())
        } else {
            Ok(())
        }
    }
}

fn status(result: impl FnOnce() -> io::Result<()>) -> u32 {
    match catch_unwind(AssertUnwindSafe(result)) {
        Ok(Ok(())) => 0,
        Ok(Err(error)) => error
            .raw_os_error()
            .map_or(ERROR_GEN_FAILURE, |code| code as u32),
        Err(_) => ERROR_GEN_FAILURE,
    }
}

/// # Safety
/// Output points to writable pointer storage. On success the caller owns
/// the returned cancellation object until all listeners/callbacks finish.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn weasel_pipe_stop_create(output: *mut *mut Cancellation) -> u32 {
    if output.is_null() {
        return ERROR_INVALID_PARAMETER;
    }
    status(|| {
        let stop = Box::new(Cancellation::new()?);
        // SAFETY: caller supplies writable pointer storage.
        unsafe { output.write(Box::into_raw(stop)) };
        Ok(())
    })
}

/// # Safety
/// Stop must remain live throughout the call; may be invoked from any thread.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn weasel_pipe_stop_request(stop: *const Cancellation) {
    // SAFETY: the owner keeps the shared cancellation live.
    if let Some(stop) = unsafe { stop.as_ref() } {
        stop.signal();
    }
}

/// # Safety
/// Non-null stop comes from weasel_pipe_stop_create and must be released
/// only after all uses, only once.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn weasel_pipe_stop_free(stop: *mut Cancellation) {
    if !stop.is_null() {
        // SAFETY: ownership transfers back from the native RAII owner.
        drop(unsafe { Box::from_raw(stop) });
    }
}

/// # Safety
/// Name points to name_len readable UTF-16 units, excluding the terminator.
/// Stop is a live cancellation object. Handler/context remain valid for
/// concurrent, synchronous, non-unwinding invocations until this call returns.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn weasel_pipe_listen(
    name: *const u16,
    name_len: usize,
    weasel_security: c_int,
    stop: *const Cancellation,
    handler: Option<Handler>,
    context: *const c_void,
) -> u32 {
    if name.is_null() || name_len > isize::MAX as usize / 2 || stop.is_null() {
        return ERROR_INVALID_PARAMETER;
    }
    let Some(handler) = handler else {
        return ERROR_INVALID_PARAMETER;
    };
    status(|| {
        // SAFETY: supplied by the native host for this entire blocking call.
        let name = unsafe { slice::from_raw_parts(name, name_len) };
        // SAFETY: the native owner retains the cancellation token until listen returns.
        let stop = unsafe { &*stop };
        let callback = Callback { context, handler };
        server::listen(name, weasel_security != 0, stop, |frame, reply| {
            callback.invoke(frame, reply)
        })
    })
}

/// # Safety
/// Reply is the exclusive writer passed to the currently executing callback;
/// body contains len readable UTF-16 units, only for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_pipe_append_reply(
    reply: *mut c_void,
    body: *const u16,
    len: usize,
) -> u32 {
    if reply.is_null() || (len != 0 && body.is_null()) || len > isize::MAX as usize / 2 {
        return ERROR_INVALID_PARAMETER;
    }
    status(|| {
        // SAFETY: the pointer refers to the actual live scoped writer.
        let writer = unsafe { &mut *reply.cast::<ReplyWriter<'_>>() };
        // No need to read an oversized source; preserve header-only overflow
        // with the same behavior as a bounded native output stream.
        let body = if len == 0 {
            &[]
        } else {
            // SAFETY: the native callback retains this buffer through the call.
            unsafe { slice::from_raw_parts(body, len) }
        };
        writer.append(body);
        Ok(())
    })
}

/// # Safety
/// Reply is the exclusive writer passed to the currently executing callback.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_pipe_send_reply(reply: *mut c_void, result: u32) -> u32 {
    if reply.is_null() {
        return ERROR_INVALID_PARAMETER;
    }
    status(|| {
        // SAFETY: the scoped callback owns the exclusive writer.
        unsafe { &mut *reply.cast::<ReplyWriter<'_>>() }.send(ReplyHeader(result))
    })
}
