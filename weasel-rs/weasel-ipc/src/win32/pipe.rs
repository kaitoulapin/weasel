//! Shared overlapped pipe-handle acquisition.
use std::{
    io,
    os::windows::io::{FromRawHandle, OwnedHandle},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE},
    Storage::FileSystem::{CreateFileW, FILE_FLAG_OVERLAPPED, OPEN_EXISTING},
};

pub(crate) fn open_overlapped(name: &[u16]) -> io::Result<OwnedHandle> {
    if name.last() != Some(&0) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    // SAFETY: name has a terminator within the borrowed allocation. No
    // inheritable security attributes or template handle are supplied.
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
    if raw == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: successful CreateFileW returns a newly owned handle.
    Ok(unsafe { OwnedHandle::from_raw_handle(raw) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipe_open_rejects_unterminated_names_before_native_call() {
        for name in [&[][..], &[0x41][..]] {
            assert_eq!(
                open_overlapped(name).unwrap_err().kind(),
                io::ErrorKind::InvalidInput
            );
        }
    }
}
