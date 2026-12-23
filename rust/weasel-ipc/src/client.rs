use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::{null, null_mut};

use crate::{REPLY_HEADER_BYTES, ReplyHeader, RequestHeader};

use windows_sys::Win32::Foundation::{
    ERROR_BROKEN_PIPE, ERROR_NO_DATA, ERROR_PIPE_BUSY, ERROR_PIPE_NOT_CONNECTED, ERROR_SEM_TIMEOUT,
    GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{CreateFileW, OPEN_EXISTING, ReadFile, WriteFile};
use windows_sys::Win32::System::Pipes::{
    PIPE_READMODE_MESSAGE, SetNamedPipeHandleState, WaitNamedPipeW,
};
use windows_sys::Win32::System::WindowsProgramming::GetUserNameW;

/// Synchronous message-mode connection for header-only control requests.
/// A disconnected write can reconnect once; a lost reply is never replayed.
pub struct HeaderClient {
    name: Box<[u16]>,
    pipe: Option<OwnedHandle>,
}

impl HeaderClient {
    pub fn connect(name: &[u16]) -> io::Result<Self> {
        if name.is_empty() || name.contains(&0) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let name = name.iter().copied().chain([0]).collect::<Box<_>>();
        let pipe = Self::open(&name)?;
        Ok(Self {
            name,
            pipe: Some(pipe),
        })
    }

    fn open(name: &[u16]) -> io::Result<OwnedHandle> {
        loop {
            // SAFETY: connect built a NUL-terminated name. A synchronous
            // client does not need security attributes or a template handle.
            let raw = unsafe {
                CreateFileW(
                    name.as_ptr(),
                    GENERIC_READ | GENERIC_WRITE,
                    0,
                    null(),
                    OPEN_EXISTING,
                    0,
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
            // SAFETY: same NUL-terminated name as CreateFileW. Continue
            // waiting while all instances are busy, as the C++ client did.
            if unsafe { WaitNamedPipeW(name.as_ptr(), 500) } == 0 {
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

        let mut pipe = match self.pipe.take() {
            Some(pipe) => pipe,
            None => Self::open(&self.name)?,
        };
        if let Err(error) = write(&pipe, &request) {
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
            pipe = Self::open(&self.name)?;
            write(&pipe, &request)?;
        }

        // The server writes one DWORD after handling the message (zero is
        // normal). Reading it is sufficient; a separate flush adds no ordering.
        let mut reply = [0; REPLY_HEADER_BYTES];
        read(&pipe, &mut reply)?;
        self.pipe = Some(pipe);
        Ok(ReplyHeader::decode(reply))
    }
}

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
