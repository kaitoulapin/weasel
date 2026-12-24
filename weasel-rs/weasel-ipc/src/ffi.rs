//! Synchronous native transport adapter. Neither the request view nor reply
//! writer is retained beyond the callback. Exceptions are caught in C++.

use std::ffi::c_void;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::slice;

use windows_sys::Win32::Foundation::{ERROR_GEN_FAILURE, ERROR_INVALID_PARAMETER};

use crate::server::ReplyWriter;

#[cfg(feature = "test-transport")]
mod test_transport;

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
