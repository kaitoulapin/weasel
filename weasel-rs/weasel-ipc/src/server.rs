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

fn create_pipe(name: &[u16], security: &PipeSecurity) -> io::Result<OwnedHandle> {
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
    Ok(unsafe { OwnedHandle::from_raw_handle(raw) })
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
        let mut waiting_pipe = None;
        let mut standby = None;
        while !stop.requested() {
            let pipe = match waiting_pipe
                .take()
                .map_or_else(|| create_pipe(&name, &security), Ok)
            {
                Ok(pipe) => pipe,
                Err(_) if stop.wait(RETRY_MILLIS)? => break,
                Err(_) => continue,
            };

            // One worker can park before the next connection arrives.
            // If speculative creation fails, retain the on-demand path.
            if standby.is_none() {
                let (tx, rx) = std::sync::mpsc::sync_channel::<OwnedHandle>(1);
                let handler = &handler;
                if let Ok(worker) = thread::Builder::new().spawn_scoped(scope, move || {
                    if let Ok(pipe) = rx.recv() {
                        let _ = serve(pipe, stop, handler);
                    }
                }) {
                    workers.push(worker);
                    standby = Some(tx);
                }
            }

            let connected = io.connect(pipe.as_handle(), stop);
            if stop.requested() {
                break;
            }

            // Reserve the next pipe instance before handing off or dropping
            // this one. A fast client may otherwise close the last instance
            // before the listener can create another, making the name vanish.
            // ConnectNamedPipe also accepts a client that opens the reserved
            // instance before we post its overlapped connect operation.
            waiting_pipe = create_pipe(&name, &security).ok();

            if connected.is_err() {
                drop(pipe);
                if stop.wait(RETRY_MILLIS)? {
                    break;
                }
                continue;
            }
            if stop.requested() {
                break;
            }

            // The channel holds at most one pipe, and the sender is used
            // exactly once. A lost standby cannot stall the listener.
            let fallback = match standby.take() {
                Some(tx) => match tx.try_send(pipe) {
                    Ok(()) => None,
                    Err(
                        std::sync::mpsc::TrySendError::Full(pipe)
                        | std::sync::mpsc::TrySendError::Disconnected(pipe),
                    ) => Some(pipe),
                },
                None => Some(pipe),
            };
            if let Some(pipe) = fallback {
                let handler = &handler;
                workers.push(thread::Builder::new().spawn_scoped(scope, move || {
                    // A malformed, closed or cancelled peer affects only itself.
                    let _ = serve(pipe, stop, handler);
                })?);
            }

            let mut index = 0;
            while index < workers.len() {
                if workers[index].is_finished() {
                    let _ = workers.swap_remove(index).join();
                } else {
                    index += 1;
                }
            }
        }
        stop.signal();
        drop(waiting_pipe);
        drop(standby);
        for worker in workers {
            let _ = worker.join();
        }
        Ok(())
    })
}
