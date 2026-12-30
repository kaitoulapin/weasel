//! Native client connection and Windows account lookup.
use std::{
    io,
    os::windows::io::{AsRawHandle, OwnedHandle},
    ptr::null,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{ERROR_PIPE_BUSY, ERROR_SEM_TIMEOUT},
    System::{
        Pipes::{PIPE_READMODE_MESSAGE, SetNamedPipeHandleState, WaitNamedPipeW},
        WindowsProgramming::GetUserNameW,
    },
};

pub(crate) fn open_pipe(name: &[u16], deadline: Instant) -> io::Result<OwnedHandle> {
    loop {
        let wait = remaining(deadline)?.min(500);
        let error = match super::pipe::open_overlapped(name) {
            Ok(pipe) => {
                // SAFETY: the pipe is live; only the read mode is changed.
                if unsafe {
                    SetNamedPipeHandleState(
                        pipe.as_raw_handle(),
                        &PIPE_READMODE_MESSAGE,
                        null(),
                        null(),
                    )
                } == 0
                {
                    return Err(io::Error::last_os_error());
                }
                return Ok(pipe);
            }
            Err(error) => error,
        };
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

pub(crate) fn deadline(timeout: Duration) -> io::Result<Instant> {
    Instant::now()
        .checked_add(timeout)
        .ok_or_else(|| io::ErrorKind::InvalidInput.into())
}
pub(crate) fn remaining(deadline: Instant) -> io::Result<u32> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return Err(io::ErrorKind::TimedOut.into());
    }
    Ok(left.as_millis().max(1).min(u128::from(u32::MAX - 1)) as u32)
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

/// Borrow initialized UTF-16 storage as a byte slice for native I/O.
pub(crate) fn utf16_bytes_mut(units: &mut [u16]) -> &mut [u8] {
    let len = std::mem::size_of_val(units);
    // SAFETY: all u16 bit patterns are valid; the byte view exclusively
    // borrows exactly the same initialized allocation for its lifetime.
    unsafe { std::slice::from_raw_parts_mut(units.as_mut_ptr().cast::<u8>(), len) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mutable_byte_view_preserves_utf16_storage_and_length() {
        let mut units = [0x1234u16, 0xd800, 0];
        let bytes = utf16_bytes_mut(&mut units);
        assert_eq!(bytes, &[0x34, 0x12, 0, 0xd8, 0, 0]);
        bytes[4..].copy_from_slice(&[0xff, 0xff]);
        assert_eq!(units, [0x1234, 0xd800, 0xffff]);
        assert!(utf16_bytes_mut(&mut []).is_empty());
    }
}
