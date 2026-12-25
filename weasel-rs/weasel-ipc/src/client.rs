use crate::overlapped::{Cancellation, OverlappedIo};
use std::io;
#[cfg(test)]
use std::os::windows::io::AsRawHandle;
use std::os::windows::io::{AsHandle, FromRawHandle, OwnedHandle};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use crate::{REPLY_HEADER_BYTES, ReplyHeader, RequestHeader};

use windows_sys::Win32::Foundation::{
    ERROR_BROKEN_PIPE, ERROR_NO_DATA, ERROR_PIPE_BUSY, ERROR_PIPE_NOT_CONNECTED, ERROR_SEM_TIMEOUT,
    GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_FLAG_OVERLAPPED, OPEN_EXISTING};
#[cfg(test)]
use windows_sys::Win32::Storage::FileSystem::{ReadFile, WriteFile};
use windows_sys::Win32::System::Pipes::{
    PIPE_READMODE_MESSAGE, SetNamedPipeHandleState, WaitNamedPipeW,
};
use windows_sys::Win32::System::WindowsProgramming::GetUserNameW;

/// Synchronous message-mode connection for header-only control requests.
/// A disconnected write can reconnect once; a lost reply is never replayed.
/// The deadline covers connect/reconnect, write and reply; cancellation drains native I/O.
pub struct HeaderClient {
    name: Box<[u16]>,
    pipe: Option<OwnedHandle>,
    timeout: Duration,
}

impl HeaderClient {
    pub fn connect(name: &[u16]) -> io::Result<Self> {
        Self::connect_with_timeout(name, Duration::from_secs(30))
    }

    pub fn connect_with_timeout(name: &[u16], timeout: Duration) -> io::Result<Self> {
        if name.is_empty() || name.contains(&0) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let name = name.iter().copied().chain([0]).collect::<Box<_>>();
        let pipe = Self::open(&name, deadline(timeout)?)?;
        Ok(Self {
            name,
            pipe: Some(pipe),
            timeout,
        })
    }

    fn open(name: &[u16], deadline: Instant) -> io::Result<OwnedHandle> {
        loop {
            let wait = remaining(deadline)?.min(500);
            // SAFETY: connect built a NUL-terminated name. The overlapped
            // client uses no inheritable security attributes or template.
            let raw = unsafe {
                CreateFileW(
                    name.as_ptr(),
                    GENERIC_READ | GENERIC_WRITE,
                    0,
                    null(),
                    OPEN_EXISTING,
                    FILE_FLAG_OVERLAPPED,
                    null_mut(),
                )
            };
            if raw != INVALID_HANDLE_VALUE {
                // SAFETY: CreateFileW returned a new, owned handle.
                let pipe = unsafe { OwnedHandle::from_raw_handle(raw) };
                // SAFETY: the pipe is live; only the read mode is changed.
                if unsafe { SetNamedPipeHandleState(raw, &PIPE_READMODE_MESSAGE, null(), null()) }
                    == 0
                {
                    return Err(io::Error::last_os_error());
                }
                return Ok(pipe);
            }
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(ERROR_PIPE_BUSY as i32) {
                return Err(error);
            }
            // SAFETY: same NUL-terminated name as CreateFileW. Bound each wait
            // by the remaining transaction deadline.
            if unsafe { WaitNamedPipeW(name.as_ptr(), wait) } == 0 {
                let error = io::Error::last_os_error();
                if error.raw_os_error() != Some(ERROR_SEM_TIMEOUT as i32) {
                    return Err(error);
                }
            }
        }
    }

    /// Sends a fixed-size request and expects exactly one reply DWORD.
    /// Commands that return response bodies require a different client.
    pub fn send(&mut self, request: RequestHeader) -> io::Result<ReplyHeader> {
        let request = request.encode();
        let deadline = deadline(self.timeout)?;
        let mut io = OverlappedIo::new()?;
        let stop = Cancellation::new()?;
        let write = |pipe: &OwnedHandle, io: &mut OverlappedIo| -> io::Result<()> {
            if io.write(pipe.as_handle(), &stop, &request, remaining(deadline)?)? != request.len() {
                return Err(io::ErrorKind::WriteZero.into());
            }
            Ok(())
        };
        let mut pipe = match self.pipe.take() {
            Some(pipe) => pipe,
            None => Self::open(&self.name, deadline)?,
        };
        if let Err(error) = write(&pipe, &mut io) {
            if !matches!(
                error.raw_os_error().map(|code| code as u32),
                Some(ERROR_BROKEN_PIPE | ERROR_NO_DATA | ERROR_PIPE_NOT_CONNECTED)
            ) {
                return Err(error);
            }

            // The server may have restarted since the previous request. Only
            // reconnect when the write hit a disconnected pipe; never replay
            // after a successful write and a lost acknowledgement.
            drop(pipe);
            pipe = Self::open(&self.name, deadline)?;
            write(&pipe, &mut io)?;
        }

        // The server writes one DWORD after handling the message (zero is
        // normal). Reading it is sufficient; a separate flush adds no ordering.
        let mut reply = [0; REPLY_HEADER_BYTES];
        if io.read(pipe.as_handle(), &stop, &mut reply, remaining(deadline)?)? != reply.len() {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.pipe = Some(pipe);
        Ok(ReplyHeader::decode(reply))
    }
}

fn deadline(timeout: Duration) -> io::Result<Instant> {
    Instant::now()
        .checked_add(timeout)
        .ok_or_else(|| io::ErrorKind::InvalidInput.into())
}
fn remaining(deadline: Instant) -> io::Result<u32> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return Err(io::ErrorKind::TimedOut.into());
    }
    Ok(left.as_millis().max(1).min(u128::from(u32::MAX - 1)) as u32)
}

// Synchronous fixtures only; production uses the shared cancellation-safe adapter.
#[cfg(test)]
fn write<const N: usize>(pipe: &OwnedHandle, buffer: &[u8; N]) -> io::Result<()> {
    let mut written = 0;
    let size = u32::try_from(buffer.len()).map_err(|_| io::ErrorKind::InvalidInput)?;
    // SAFETY: the synchronous handle and initialized buffer are live through
    // the call; the byte count is writable and no OVERLAPPED is used.
    if unsafe {
        WriteFile(
            pipe.as_raw_handle(),
            buffer.as_ptr(),
            size,
            &mut written,
            null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    if written != size {
        return Err(io::ErrorKind::WriteZero.into());
    }
    Ok(())
}

#[cfg(test)]
fn read<const N: usize>(pipe: &OwnedHandle, buffer: &mut [u8; N]) -> io::Result<()> {
    let mut received = 0;
    let size = u32::try_from(buffer.len()).map_err(|_| io::ErrorKind::InvalidInput)?;
    // SAFETY: the synchronous handle, output buffer and count are live through
    // the call. No overlapped work can outlive the borrowed buffer.
    if unsafe {
        ReadFile(
            pipe.as_raw_handle(),
            buffer.as_mut_ptr(),
            size,
            &mut received,
            null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    if received != size {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(())
}

/// Resolves the legacy pipe for the current Windows account.
pub fn current_user_pipe_name() -> io::Result<Vec<u16>> {
    Ok(crate::pipe_name_for_user(&current_username()?))
}

/// Current Windows account name as raw UTF-16 code units, without NUL.
pub fn current_username() -> io::Result<Vec<u16>> {
    // UNLEN (256) plus the terminator, as required by GetUserNameW.
    let mut username = [0u16; 257];
    let mut len = 257;
    // SAFETY: the buffer is writable for the supplied UTF-16 unit count.
    if unsafe { GetUserNameW(username.as_mut_ptr(), &mut len) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let len = username
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(username.len());
    Ok(username[..len].to_vec())
}

#[cfg(test)]
mod tests;
