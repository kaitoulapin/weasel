//! Windows message-mode pipe listener. The native UI host signals Rust
//! cancellation and continues pumping sent window messages while joining this call.

mod security;

use std::io;
use std::os::windows::io::{AsHandle, AsRawHandle, FromRawHandle, OwnedHandle};
use std::{sync::Arc, thread};

use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX};
use windows_sys::Win32::System::Pipes::{
    CreateNamedPipeW, PIPE_READMODE_MESSAGE, PIPE_TYPE_MESSAGE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows_sys::Win32::System::Threading::INFINITE;

pub use crate::overlapped::Cancellation;
use crate::overlapped::{OverlappedIo, SignalOnDrop, aborted};
use crate::{
    MAX_BODY_BYTES, MAX_FRAME_BYTES, REPLY_HEADER_BYTES, REQUEST_HEADER_BYTES, ReplyHeader,
    RequestFrame, frame::append_utf16,
};
use security::PipeSecurity;

const RETRY_MILLIS: u32 = 50;

/// A reply may only be sent while handling this connection's current request.
pub struct ReplyWriter<'a> {
    pipe: &'a Arc<OwnedHandle>,
    stop: &'a Cancellation,
    io: &'a mut OverlappedIo,
    buffer: &'a mut Vec<u8>,
    overflowed: bool,
}

/// Owned, read-only liveness probe for a queued invocation. It shares the
/// connection's existing handle (not another handle or thread).
pub struct PeerProbe(Arc<OwnedHandle>);

impl PeerProbe {
    pub fn connected(&self) -> bool {
        use windows_sys::Win32::System::Pipes::PeekNamedPipe;
        // SAFETY: this owns a live overlapped pipe handle. The probe consumes
        // no bytes; all optional output pointers are null.
        unsafe {
            PeekNamedPipe(
                self.0.as_raw_handle() as _,
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            ) != 0
        }
    }
}

impl ReplyWriter<'_> {
    pub fn peer_probe(&self) -> PeerProbe {
        PeerProbe(Arc::clone(self.pipe))
    }

    pub fn append(&mut self, body: &[u16]) {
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

    pub fn send(&mut self, header: ReplyHeader) -> io::Result<()> {
        self.buffer[..REPLY_HEADER_BYTES].copy_from_slice(&header.encode());
        let bytes = self.buffer.as_slice();
        let written = self
            .io
            .write(self.pipe.as_handle(), self.stop, bytes, INFINITE)?;
        if written != bytes.len() {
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
    io.connect(pipe.as_handle(), stop)?;
    Ok(pipe)
}

fn serve(
    pipe: OwnedHandle,
    stop: &Cancellation,
    handler: &(impl Fn(RequestFrame<'_>, &mut ReplyWriter<'_>) -> io::Result<()> + Sync),
) -> io::Result<()> {
    let pipe = Arc::new(pipe);
    let mut io = OverlappedIo::new()?;
    // One read of an entire message, including its header. Keep buffers
    // per connection and reuse them for successive requests.
    let mut input = vec![0; REQUEST_HEADER_BYTES + MAX_BODY_BYTES];
    let mut output = vec![0; REPLY_HEADER_BYTES];
    while !stop.requested() {
        let count = io.read(pipe.as_handle(), stop, &mut input, INFINITE)?;
        if stop.requested() {
            return Err(aborted());
        }
        let bytes = input.get(..count).ok_or(io::ErrorKind::InvalidData)?;
        let frame = RequestFrame::decode(bytes)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        output.truncate(REPLY_HEADER_BYTES);
        let mut reply = ReplyWriter {
            pipe: &pipe,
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
pub fn listen(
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
