//! Message-mode client transport for the legacy request/reply protocol.
//! No worker or runtime is created in the injected TSF host.
use super::{deadline, open_pipe, remaining};
use crate::overlapped::{Cancellation, OverlappedIo, TransferFailure};
use crate::{
    MAX_BODY_BYTES, REPLY_HEADER_BYTES, ReplyFrame, ReplyHeader, RequestFrame, RequestHeader,
};
use std::io;
use std::os::windows::io::{AsHandle, OwnedHandle};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{
    ERROR_BROKEN_PIPE, ERROR_INVALID_DATA, ERROR_NO_DATA, ERROR_PIPE_NOT_CONNECTED, ERROR_TIMEOUT,
    ERROR_WRITE_FAULT,
};

pub struct MessageClient {
    name: Box<[u16]>,
    pipe: Option<OwnedHandle>,
    completion: Option<(OverlappedIo, Cancellation)>,
    request: Vec<u8>,
    // Windows is little endian. Store reply bytes in initialized, aligned UTF-16
    // units so the caller can borrow its body without a second decode allocation.
    reply: Vec<u16>,
    received: usize,
}

impl MessageClient {
    pub fn new(name: &[u16]) -> Self {
        Self {
            name: name.iter().copied().chain([0]).collect(),
            pipe: None,
            completion: None,
            request: Vec::new(),
            reply: Vec::new(),
            received: 0,
        }
    }

    pub fn connected(&self) -> bool {
        self.pipe.is_some()
    }

    pub fn connect(&mut self, timeout: Duration) -> io::Result<()> {
        if self.pipe.is_none() {
            if self.name.len() <= 1 || self.name[..self.name.len() - 1].contains(&0) {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            self.pipe = Some(open_pipe(&self.name, deadline(timeout)?)?);
        }
        Ok(())
    }

    pub fn disconnect(&mut self) {
        self.pipe = None;
        self.received = 0;
    }

    pub fn response(&self) -> &[u16] {
        if self.received > REPLY_HEADER_BYTES {
            &self.reply[REPLY_HEADER_BYTES / 2..self.received / 2]
        } else {
            &[]
        }
    }

    pub fn transact(
        &mut self,
        header: RequestHeader,
        body: &[u16],
        timeout: Duration,
    ) -> io::Result<ReplyHeader> {
        self.transact_with_capacity(header, body, timeout, MAX_BODY_BYTES + REPLY_HEADER_BYTES)
    }

    pub(super) fn transact_header(
        &mut self,
        header: RequestHeader,
        timeout: Duration,
    ) -> io::Result<ReplyHeader> {
        self.transact_with_capacity(header, &[], timeout, REPLY_HEADER_BYTES)
    }

    fn transact_with_capacity(
        &mut self,
        header: RequestHeader,
        body: &[u16],
        timeout: Duration,
        reply_capacity: usize,
    ) -> io::Result<ReplyHeader> {
        self.received = 0;
        let end = deadline(timeout)?;
        let result = self.exchange(header, body, end, reply_capacity);
        if result.is_err() {
            self.disconnect();
        }
        result
    }

    fn exchange(
        &mut self,
        header: RequestHeader,
        body: &[u16],
        end: Instant,
        reply_capacity: usize,
    ) -> io::Result<ReplyHeader> {
        if self.pipe.is_none() {
            if self.name.len() <= 1 || self.name[..self.name.len() - 1].contains(&0) {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            self.pipe =
                Some(open_pipe(&self.name, end).map_err(|_| os_error(ERROR_PIPE_NOT_CONNECTED))?);
        }
        RequestFrame::encode_into(header, body, &mut self.request)
            .map_err(|_| os_error(ERROR_INVALID_DATA))?;
        if self.completion.is_none() {
            self.completion = Some((OverlappedIo::new()?, Cancellation::new()?));
        }
        let (io, stop) = self
            .completion
            .as_mut()
            .ok_or_else(|| io::Error::other("missing completion"))?;
        let write = |pipe: &OwnedHandle, io: &mut OverlappedIo| -> Result<usize, TransferFailure> {
            let wait = remaining(end).map_err(|error| TransferFailure {
                error,
                issued: false,
            })?;
            io.client_write(pipe.as_handle(), stop, &self.request, wait)
        };
        let mut pipe = self
            .pipe
            .take()
            .ok_or_else(|| os_error(ERROR_PIPE_NOT_CONNECTED))?;
        let written = match write(&pipe, io) {
            Ok(written) => written,
            Err(failure) if !failure.issued && disconnected(&failure.error) => {
                drop(pipe);
                pipe =
                    open_pipe(&self.name, end).map_err(|_| os_error(ERROR_PIPE_NOT_CONNECTED))?;
                write(&pipe, io).map_err(|failure| failure.error)?
            }
            Err(failure) => return Err(failure.error),
        };
        if written != self.request.len() {
            return Err(os_error(ERROR_WRITE_FAULT));
        }
        self.reply.resize(reply_capacity / 2, 0);
        // SAFETY: u16 has no invalid bit pattern and the byte view exclusively
        // borrows precisely the initialized storage for the duration of the read.
        let bytes = unsafe {
            std::slice::from_raw_parts_mut(
                self.reply.as_mut_ptr().cast::<u8>(),
                self.reply.len() * 2,
            )
        };
        // A descheduled host may reach this point after the deadline. Read once
        // with zero wait, accepting only a reply already available or completed.
        let wait = remaining(end).unwrap_or(0);
        let count = io.client_read(pipe.as_handle(), stop, bytes, wait)?;
        if count < REPLY_HEADER_BYTES {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let frame = ReplyFrame::decode(
            bytes
                .get(..count)
                .ok_or_else(|| os_error(ERROR_INVALID_DATA))?,
        )
        .map_err(|_| os_error(ERROR_INVALID_DATA))?;
        self.received = count;
        self.pipe = Some(pipe);
        Ok(frame.header)
    }
}

fn disconnected(error: &io::Error) -> bool {
    matches!(
        error.raw_os_error().map(|code| code as u32),
        Some(ERROR_BROKEN_PIPE | ERROR_NO_DATA | ERROR_PIPE_NOT_CONNECTED)
    )
}
pub(super) fn os_error(code: u32) -> io::Error {
    io::Error::from_raw_os_error(code as i32)
}

pub(super) fn native_error(error: &io::Error) -> u32 {
    error
        .raw_os_error()
        .map(|code| code as u32)
        .unwrap_or_else(|| match error.kind() {
            io::ErrorKind::TimedOut => ERROR_TIMEOUT,
            _ => ERROR_INVALID_DATA,
        })
}
