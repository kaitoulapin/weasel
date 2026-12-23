//! Windows message-mode pipe listener. The native UI host signals Rust
//! cancellation and continues pumping sent window messages while joining this call.

mod overlapped;
mod security;

use std::io;
use std::os::windows::io::{AsHandle, AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use std::ptr::null_mut;
use std::thread;

use windows_sys::Win32::Foundation::{ERROR_PIPE_CONNECTED, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX, ReadFile, WriteFile,
};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_MESSAGE, PIPE_TYPE_MESSAGE,
    PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};

use crate::{
    MAX_BODY_BYTES, MAX_FRAME_BYTES, REPLY_HEADER_BYTES, REQUEST_HEADER_BYTES, ReplyHeader,
    RequestFrame, frame::append_utf16,
};
pub(crate) use overlapped::Cancellation;
use overlapped::{OverlappedIo, SignalOnDrop, aborted};
use security::PipeSecurity;

const RETRY_MILLIS: u32 = 50;

/// A reply may only be sent while handling this connection's current request.
pub(crate) struct ReplyWriter<'a> {
    pipe: BorrowedHandle<'a>,
    stop: &'a Cancellation,
    io: &'a mut OverlappedIo,
    buffer: &'a mut Vec<u8>,
    overflowed: bool,
}

impl ReplyWriter<'_> {
    pub(crate) fn append(&mut self, body: &[u16]) {
        if self.overflowed {
            return;
        }
        if body.len() > (MAX_FRAME_BYTES - self.buffer.len()) / 2 {
            // Preserve the old spanstream behavior: a failed write emits
            // only the fixed reply header, never a truncated text archive.
            self.buffer.truncate(REPLY_HEADER_BYTES);
            self.overflowed = true;
            return;
        }
        append_utf16(body, self.buffer);
    }

    pub(crate) fn send(&mut self, header: ReplyHeader) -> io::Result<()> {
        self.buffer[..REPLY_HEADER_BYTES].copy_from_slice(&header.encode());
        let bytes = self.buffer.as_slice();
        // SAFETY: the buffer and pipe remain borrowed through completion
        // or cancellation; the worker is the only user of this I/O event.
        let written = unsafe {
            self.io.run(self.pipe, self.stop, |operation| {
                WriteFile(
                    self.pipe.as_raw_handle(),
                    bytes.as_ptr(),
                    bytes.len() as u32,
                    null_mut(),
                    operation,
                )
            })
        }?;
        if written as usize != bytes.len() {
            return Err(io::ErrorKind::WriteZero.into());
        }
        self.buffer.truncate(REPLY_HEADER_BYTES);
        self.overflowed = false;
        // Do not flush or DisconnectNamedPipe: the peer may read the
        // shutdown acknowledgement only after the listener has exited.
        Ok(())
    }
}

fn accept(
    name: &[u16],
    security: &PipeSecurity,
    stop: &Cancellation,
    io: &mut OverlappedIo,
) -> io::Result<OwnedHandle> {
    // SAFETY: listen owns the terminated name and the security descriptor
    // through CreateNamedPipeW. The new endpoint is overlapped, message mode.
    let raw = unsafe {
        CreateNamedPipeW(
            name.as_ptr(),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED,
            PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT,
            PIPE_UNLIMITED_INSTANCES,
            MAX_FRAME_BYTES as u32,
            MAX_FRAME_BYTES as u32,
            0,
            security.as_ptr(),
        )
    };
    if raw == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: successful CreateNamedPipeW returns exclusive ownership.
    let pipe = unsafe { OwnedHandle::from_raw_handle(raw) };
    // SAFETY: no buffers; the borrowed pipe remains live through completion.
    let result = unsafe {
        io.run(pipe.as_handle(), stop, |operation| {
            ConnectNamedPipe(raw, operation)
        })
    };
    match result {
        Ok(_) => Ok(pipe),
        // A client can connect between CreateNamedPipe and ConnectNamedPipe.
        Err(error) if error.raw_os_error() == Some(ERROR_PIPE_CONNECTED as i32) => Ok(pipe),
        Err(error) => Err(error),
    }
}

fn serve(
    pipe: OwnedHandle,
    stop: &Cancellation,
    handler: &(impl Fn(RequestFrame<'_>, &mut ReplyWriter<'_>) -> io::Result<()> + Sync),
) -> io::Result<()> {
    let mut io = OverlappedIo::new()?;
    // One read of an entire message, including its header. Keep buffers
    // per connection and reuse them for successive requests.
    let mut input = vec![0; REQUEST_HEADER_BYTES + MAX_BODY_BYTES];
    let mut output = vec![0; REPLY_HEADER_BYTES];
    while !stop.requested() {
        // SAFETY: this exclusive buffer and pipe stay live until the read
        // completes or is cancelled and drained.
        let count = unsafe {
            io.run(pipe.as_handle(), stop, |operation| {
                ReadFile(
                    pipe.as_raw_handle(),
                    input.as_mut_ptr(),
                    input.len() as u32,
                    null_mut(),
                    operation,
                )
            })
        }?;
        if stop.requested() {
            return Err(aborted());
        }
        let bytes = input
            .get(..count as usize)
            .ok_or(io::ErrorKind::InvalidData)?;
        let frame = RequestFrame::decode(bytes)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        output.truncate(REPLY_HEADER_BYTES);
        let mut reply = ReplyWriter {
            pipe: pipe.as_handle(),
            stop,
            io: &mut io,
            buffer: &mut output,
            overflowed: false,
        };
        handler(frame, &mut reply)?;
    }
    Ok(())
}

/// Blocks until stop is requested and every connection is drained.
pub(crate) fn listen(
    name: &[u16],
    weasel_security: bool,
    stop: &Cancellation,
    handler: impl Fn(RequestFrame<'_>, &mut ReplyWriter<'_>) -> io::Result<()> + Sync,
) -> io::Result<()> {
    if name.is_empty() || name.contains(&0) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let name = name.iter().copied().chain([0]).collect::<Vec<_>>();
    let security = PipeSecurity::new(weasel_security)?;
    let mut io = OverlappedIo::new()?;
    thread::scope(|scope| {
        let _signal = SignalOnDrop(stop);
        let mut workers: Vec<thread::ScopedJoinHandle<'_, ()>> = Vec::new();
        while !stop.requested() {
            let pipe = match accept(&name, &security, stop, &mut io) {
                Ok(pipe) => pipe,
                Err(_) if stop.wait(RETRY_MILLIS)? => break,
                Err(_) => continue,
            };
            if stop.requested() {
                break;
            }
            let mut index = 0;
            while index < workers.len() {
                if workers[index].is_finished() {
                    let _ = workers.swap_remove(index).join();
                } else {
                    index += 1;
                }
            }
            let handler = &handler;
            workers.push(thread::Builder::new().spawn_scoped(scope, move || {
                // A malformed, closed or cancelled peer affects only itself.
                let _ = serve(pipe, stop, handler);
            })?);
        }
        stop.signal();
        for worker in workers {
            let _ = worker.join();
        }
        Ok(())
    })
}
