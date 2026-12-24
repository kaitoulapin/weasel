use std::{io, ptr::null_mut};
use std::{os::windows::ffi::OsStringExt, path::PathBuf};
use windows_sys::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS, ERROR_UNSUPPORTED_TYPE,
};
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_DWORD, REG_SZ, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
    RRF_SUBKEY_WOW6432KEY, RRF_SUBKEY_WOW6464KEY, RegDeleteKeyValueW, RegDeleteTreeW, RegGetValueW,
    RegSetKeyValueW,
};
use windows_sys::w;

pub fn is_unsupported_type(error: &io::Error) -> bool {
    error.raw_os_error() == Some(ERROR_UNSUPPORTED_TYPE.cast_signed())
}

pub struct CurrentUserKey {
    subkey: Vec<u16>,
}

impl CurrentUserKey {
    pub fn new(subkey: &str) -> io::Result<Self> {
        if subkey.is_empty() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(Self {
            subkey: wide(subkey)?,
        })
    }

    fn read_units(&self, name: &str) -> io::Result<Option<Vec<u16>>> {
        let name = wide(name)?;
        let mut units = [0u16; 260];
        let mut bytes = u32::try_from(std::mem::size_of_val(&units)).expect("registry buffer size");
        // SAFETY: all UTF-16 strings are terminated and the output buffer
        // and byte count are valid for the call.
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                self.subkey.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_SZ,
                null_mut(),
                units.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        match status {
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(None),
            ERROR_SUCCESS => {
                let len = units
                    .iter()
                    .position(|&unit| unit == 0)
                    .unwrap_or(units.len());
                Ok(Some(units[..len].to_vec()))
            }
            error => Err(io::Error::from_raw_os_error(error.cast_signed())),
        }
    }

    pub fn read(&self, name: &str) -> io::Result<Option<String>> {
        self.read_units(name)?
            .map(|units| {
                String::from_utf16(&units)
                    .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
            })
            .transpose()
    }

    pub fn read_os(&self, name: &str) -> io::Result<Option<std::ffi::OsString>> {
        Ok(self
            .read_units(name)?
            .map(|units| std::ffi::OsString::from_wide(&units)))
    }

    pub fn read_dword(&self, name: &str) -> io::Result<Option<u32>> {
        let name = wide(name)?;
        let mut value = 0u32;
        let mut bytes = u32::try_from(std::mem::size_of_val(&value)).expect("DWORD size");
        // SAFETY: the UTF-16 names are terminated, and the output value and
        // byte count are valid writable storage for one DWORD.
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                self.subkey.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_DWORD,
                null_mut(),
                (&mut value as *mut u32).cast(),
                &mut bytes,
            )
        };
        match status {
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(None),
            ERROR_SUCCESS => Ok(Some(value)),
            error => Err(io::Error::from_raw_os_error(error.cast_signed())),
        }
    }

    pub fn write(&self, name: &str, value: &str) -> io::Result<()> {
        let name = wide(name)?;
        let value = wide(value)?;
        let bytes = u32::try_from(std::mem::size_of_val(value.as_slice()))
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        // SAFETY: the key and value name are terminated; REG_SZ includes the
        // UTF-16 terminator in its byte count.
        status_result(unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                self.subkey.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                value.as_ptr().cast(),
                bytes,
            )
        })
    }

    pub fn reset(&self, name: &str) -> io::Result<()> {
        let name = wide(name)?;
        // SAFETY: both UTF-16 names are terminated and live. Delete only the
        // named value, never the rest of the key or any user files.
        let status =
            unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, self.subkey.as_ptr(), name.as_ptr()) };
        match status {
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(()),
            error => status_result(error),
        }
    }

    pub fn write_dword(&self, name: &str, value: u32) -> io::Result<()> {
        let name = wide(name)?;
        // SAFETY: the key and name are NUL-terminated and value contains one DWORD.
        status_result(unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                self.subkey.as_ptr(),
                name.as_ptr(),
                REG_DWORD,
                (&value as *const u32).cast(),
                4,
            )
        })
    }

    /// Delete this exact current-user subtree (used by isolated test fixtures).
    pub fn delete_tree(&self) -> io::Result<()> {
        // SAFETY: constructor rejects an empty or embedded-NUL subkey.
        status_result(unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, self.subkey.as_ptr()) })
    }
}

fn wide(value: &str) -> io::Result<Vec<u16>> {
    if value.contains('\0') {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(value.encode_utf16().chain([0]).collect())
}

fn status_result(status: u32) -> io::Result<()> {
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(status.cast_signed()))
    }
}

#[derive(Clone, Copy)]
pub enum RegistryView {
    X86,
    X64,
}

impl RegistryView {
    fn flag(self) -> u32 {
        match self {
            Self::X86 => RRF_SUBKEY_WOW6432KEY,
            Self::X64 => RRF_SUBKEY_WOW6464KEY,
        }
    }
}

pub fn registered_root(view: RegistryView) -> io::Result<Option<PathBuf>> {
    let mut units = [0u16; 32768];
    let mut bytes = u32::try_from(std::mem::size_of_val(&units)).expect("registry buffer size");
    // SAFETY: key/value names are terminated literals; the buffer and size
    // remain writable throughout this read-only registry query.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!(r"Software\Rime\Weasel"),
            w!("WeaselRoot"),
            RRF_RT_REG_SZ | view.flag(),
            null_mut(),
            units.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    match status {
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(None),
        ERROR_SUCCESS => {
            let len = units
                .iter()
                .position(|&unit| unit == 0)
                .unwrap_or(units.len());
            if len == 0 {
                return Err(io::Error::other("registered Weasel root is empty"));
            }
            Ok(Some(std::ffi::OsString::from_wide(&units[..len]).into()))
        }
        error => Err(io::Error::from_raw_os_error(error.cast_signed())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_truncated_registry_paths_and_values() {
        assert!(CurrentUserKey::new("").is_err());
        assert!(CurrentUserKey::new("Software\\bad\0suffix").is_err());
        let key = CurrentUserKey::new(r"Software\WeaselPlatformValidationFixture").unwrap();
        assert_eq!(
            key.read("name\0suffix").unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(
            key.write("name", "value\0suffix").unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
    }
}
