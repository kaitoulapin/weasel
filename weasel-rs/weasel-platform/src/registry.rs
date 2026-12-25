use std::{io, os::windows::ffi::OsStringExt, path::PathBuf};
use windows_registry::{CURRENT_USER, Key, LOCAL_MACHINE};
use windows_sys::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS,
    ERROR_UNSUPPORTED_TYPE,
};
use windows_sys::Win32::System::Registry::{
    KEY_QUERY_VALUE, KEY_SET_VALUE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW,
};

pub fn is_unsupported_type(error: &io::Error) -> bool {
    error.raw_os_error() == Some(ERROR_UNSUPPORTED_TYPE.cast_signed())
}

fn validate(value: &str) -> io::Result<()> {
    if value.contains('\0') {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(())
}

fn missing(error: &io::Error) -> bool {
    matches!(
        error.raw_os_error().map(i32::cast_unsigned),
        Some(ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND)
    )
}

fn optional<T>(result: io::Result<T>) -> io::Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if missing(&error) => Ok(None),
        Err(error) => Err(error),
    }
}

fn registry_error(error: windows_result::Error) -> io::Error {
    error.into()
}

// The official crate owns the key and handles writes. Its read helpers do
// not reproduce RegGetValueW's type filtering and REG_EXPAND_SZ expansion.
// Keep this one native call so legacy preferences retain their exact semantics.
#[allow(
    unsafe_code,
    reason = "RegGetValueW compatibility on an owned registry key"
)]
fn read_bytes(key: &Key, name: &str, flags: u32) -> io::Result<Vec<u8>> {
    let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let mut buffer = vec![0; if flags == RRF_RT_REG_DWORD { 4 } else { 520 }];
    const MAX_BYTES: usize = 65_536;
    loop {
        let mut len = u32::try_from(buffer.len()).expect("bounded registry buffer");
        // SAFETY: the owned key outlives the call; the name is terminated;
        // buffer and byte count are valid writable storage.
        let status = unsafe {
            RegGetValueW(
                key.as_raw().cast(),
                std::ptr::null(),
                name.as_ptr(),
                flags,
                std::ptr::null_mut(),
                buffer.as_mut_ptr().cast(),
                &mut len,
            )
        };
        match status {
            ERROR_SUCCESS => {
                buffer.truncate(len as usize);
                return Ok(buffer);
            }
            ERROR_MORE_DATA if len as usize <= MAX_BYTES && buffer.len() < MAX_BYTES => {
                buffer.resize((buffer.len() * 2).max(len as usize).min(MAX_BYTES), 0);
            }
            error => return Err(io::Error::from_raw_os_error(error.cast_signed())),
        }
    }
}

fn read_units(key: &Key, name: &str) -> io::Result<Vec<u16>> {
    let bytes = read_bytes(key, name, RRF_RT_REG_SZ)?;
    if bytes.len() % 2 != 0 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .take_while(|&unit| unit != 0)
        .collect())
}

pub struct CurrentUserKey {
    subkey: String,
}

impl CurrentUserKey {
    pub fn new(subkey: &str) -> io::Result<Self> {
        if subkey.is_empty() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        validate(subkey)?;
        Ok(Self {
            subkey: subkey.to_owned(),
        })
    }

    fn open(&self, access: u32) -> io::Result<Key> {
        Ok(CURRENT_USER.options().access(access).open(&self.subkey)?)
    }

    fn create(&self) -> io::Result<Key> {
        Ok(CURRENT_USER
            .options()
            .access(KEY_SET_VALUE)
            .create()
            .open(&self.subkey)?)
    }

    fn read_units(&self, name: &str) -> io::Result<Option<Vec<u16>>> {
        validate(name)?;
        optional(
            self.open(KEY_QUERY_VALUE)
                .and_then(|key| read_units(&key, name)),
        )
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
        validate(name)?;
        optional(self.open(KEY_QUERY_VALUE).and_then(|key| {
            let bytes = read_bytes(&key, name, RRF_RT_REG_DWORD)?;
            let bytes = <[u8; 4]>::try_from(bytes)
                .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
            Ok(u32::from_le_bytes(bytes))
        }))
    }

    pub fn write(&self, name: &str, value: &str) -> io::Result<()> {
        validate(name)?;
        validate(value)?;
        Ok(self.create()?.set_string(name, value)?)
    }

    pub fn reset(&self, name: &str) -> io::Result<()> {
        validate(name)?;
        optional(
            self.open(KEY_SET_VALUE)
                .and_then(|key| Ok(key.remove_value(name)?)),
        )?;
        Ok(())
    }

    pub fn write_dword(&self, name: &str, value: u32) -> io::Result<()> {
        validate(name)?;
        Ok(self.create()?.set_u32(name, value)?)
    }

    /// Delete this exact current-user subtree (used by isolated test fixtures).
    pub fn delete_tree(&self) -> io::Result<()> {
        Ok(CURRENT_USER.remove_tree(&self.subkey)?)
    }
}

#[derive(Clone, Copy)]
pub enum RegistryView {
    X86,
    X64,
}

fn registry_root_at(parent: &Key, subkey: &str, view: RegistryView) -> io::Result<Option<PathBuf>> {
    let mut options = parent.options();
    options.access(KEY_QUERY_VALUE);
    match view {
        RegistryView::X86 => options.wow64_32(),
        RegistryView::X64 => options.wow64_64(),
    };
    let Some(units) = optional(
        options
            .open(subkey)
            .map_err(registry_error)
            .and_then(|key| read_units(&key, "WeaselRoot")),
    )?
    else {
        return Ok(None);
    };
    if units.is_empty() {
        return Err(io::Error::other("registered Weasel root is empty"));
    }
    Ok(Some(std::ffi::OsString::from_wide(&units).into()))
}

pub fn registered_root(view: RegistryView) -> io::Result<Option<PathBuf>> {
    registry_root_at(LOCAL_MACHINE, r"Software\Rime\Weasel", view)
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

    struct Fixture {
        key: CurrentUserKey,
    }

    impl Fixture {
        fn new() -> Self {
            let nonce = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            Self {
                key: CurrentUserKey::new(&format!(
                    r"Software\WeaselPlatformTest-{}-{nonce}",
                    std::process::id()
                ))
                .unwrap(),
            }
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = self.key.delete_tree();
        }
    }

    #[allow(
        unsafe_code,
        reason = "previous Win32 registry implementation is the test oracle"
    )]
    fn legacy_query(subkey: &str, name: &str, flags: u32) -> io::Result<Option<Vec<u8>>> {
        use windows_sys::Win32::Foundation::ERROR_SUCCESS;
        use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RegGetValueW};
        let subkey: Vec<u16> = subkey.encode_utf16().chain([0]).collect();
        let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let mut data = vec![0; 520];
        let mut count = data.len() as u32;
        // SAFETY: the strings are terminated; the buffer and length are writable.
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                name.as_ptr(),
                flags,
                std::ptr::null_mut(),
                data.as_mut_ptr().cast(),
                &mut count,
            )
        };
        if status == ERROR_SUCCESS {
            data.truncate(count as usize);
            Ok(Some(data))
        } else {
            optional(Err(io::Error::from_raw_os_error(status.cast_signed())))
        }
    }

    #[test]
    fn registry_roundtrip_matches_legacy_and_preserves_exact_types() {
        use windows_sys::Win32::System::Registry::{RRF_RT_REG_DWORD, RRF_RT_REG_SZ};
        let fixture = Fixture::new();
        let key = &fixture.key;
        assert_eq!(key.read("missing").unwrap(), None);
        key.reset("missing").unwrap();
        assert_eq!(
            legacy_query(&key.subkey, "missing", RRF_RT_REG_SZ).unwrap(),
            None
        );
        assert!(CURRENT_USER.open(&key.subkey).is_err());
        for text in ["", "1", "中文𠮷", "C:\\测试\\Rime"] {
            key.write("text", text).unwrap();
            assert_eq!(key.read("text").unwrap().as_deref(), Some(text));
            let old = legacy_query(&key.subkey, "text", RRF_RT_REG_SZ)
                .unwrap()
                .unwrap();
            let expected: Vec<u8> = text
                .encode_utf16()
                .chain([0])
                .flat_map(u16::to_le_bytes)
                .collect();
            assert_eq!(old, expected);
        }
        for value in [0, 1, u32::MAX] {
            key.write_dword("number", value).unwrap();
            assert_eq!(key.read_dword("number").unwrap(), Some(value));
            assert_eq!(
                legacy_query(&key.subkey, "number", RRF_RT_REG_DWORD)
                    .unwrap()
                    .unwrap(),
                value.to_le_bytes()
            );
            assert!(is_unsupported_type(&key.read("number").unwrap_err()));
        }
        let handle = CURRENT_USER.create(&key.subkey).unwrap();
        handle.set_u64("qword", 1).unwrap();
        handle.set_expand_string("expand", "%APPDATA%").unwrap();
        for (name, flags, error) in [
            ("number", RRF_RT_REG_SZ, key.read("number").unwrap_err()),
            (
                "text",
                RRF_RT_REG_DWORD,
                key.read_dword("text").unwrap_err(),
            ),
            (
                "qword",
                RRF_RT_REG_DWORD,
                key.read_dword("qword").unwrap_err(),
            ),
        ] {
            assert_eq!(
                error.raw_os_error(),
                legacy_query(&key.subkey, name, flags)
                    .unwrap_err()
                    .raw_os_error()
            );
        }
        let expanded = legacy_query(&key.subkey, "expand", RRF_RT_REG_SZ)
            .unwrap()
            .unwrap();
        let units: Vec<u16> = expanded
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .take_while(|&u| u != 0)
            .collect();
        assert_eq!(
            key.read("expand").unwrap(),
            Some(String::from_utf16(&units).unwrap())
        );
        key.reset("text").unwrap();
        key.reset("text").unwrap();
        assert_eq!(key.read("text").unwrap(), None);
        assert_eq!(key.read_dword("number").unwrap(), Some(u32::MAX));
    }

    #[test]
    fn preserves_wide_paths_and_supports_long_values() {
        use std::os::windows::ffi::OsStrExt;
        let fixture = Fixture::new();
        let key = &fixture.key;
        let text = "路径".repeat(300);
        key.write("long", &text).unwrap();
        assert_eq!(key.read("long").unwrap(), Some(text));
        let native = CURRENT_USER.create(&key.subkey).unwrap();
        native
            .set_hstring(
                "unpaired",
                &windows_registry::HSTRING::from_wide(&[0xd800, 0x41]),
            )
            .unwrap();
        assert_eq!(
            key.read_os("unpaired")
                .unwrap()
                .unwrap()
                .encode_wide()
                .collect::<Vec<_>>(),
            [0xd800, 0x41]
        );
        assert_eq!(
            key.read("unpaired").unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        for view in [RegistryView::X86, RegistryView::X64] {
            assert_eq!(
                registry_root_at(CURRENT_USER, &key.subkey, view).unwrap(),
                None
            );
            native.set_string("WeaselRoot", "").unwrap();
            assert!(registry_root_at(CURRENT_USER, &key.subkey, view).is_err());
            native.set_string("WeaselRoot", r"C:\测试").unwrap();
            assert_eq!(
                registry_root_at(CURRENT_USER, &key.subkey, view).unwrap(),
                Some(PathBuf::from(r"C:\测试"))
            );
            native.remove_value("WeaselRoot").unwrap();
        }
    }
}
