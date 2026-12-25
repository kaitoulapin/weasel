//! Windows setup: typed registration actions and safe platform APIs.
#[allow(unsafe_code, reason = "desktop token and COM shell broker")]
mod desktop;
#[allow(unsafe_code, reason = "elevation and owned Win32 process handle")]
mod elevation;
#[allow(
    unsafe_code,
    reason = "Win32 handle-based authenticated resource removal"
)]
mod owned_file;
#[allow(
    unsafe_code,
    reason = "native TSF registration and system file ownership"
)]
mod registration;
pub use owned_file::{OwnedFileOutcome, remove_empty_owned_directory, remove_owned_file};

fn terminated(value: &std::ffi::OsStr) -> std::io::Result<Vec<u16>> {
    use std::os::windows::ffi::OsStrExt;
    let mut units: Vec<u16> = value.encode_wide().collect();
    if units.contains(&0) {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    units.push(0);
    Ok(units)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Privilege {
    Standard,
    Administrator,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DesktopState {
    Ordinary,
    Elevated,
    DifferentUser,
    NoShell,
    QueryFailed,
}

/// Valid registration actions, rather than two independent flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Registration {
    Install,
    Uninstall { clean_legacy: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeExit(std::num::NonZeroI32);

impl NativeExit {
    fn check(code: i32) -> Result<(), Self> {
        match std::num::NonZeroI32::new(code) {
            Some(code) => Err(Self(code)),
            None => Ok(()),
        }
    }
}

impl std::fmt::Display for NativeExit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}
impl std::error::Error for NativeExit {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HResultError(i32);

impl std::fmt::Display for HResultError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "HRESULT 0x{:08X}", self.0.cast_unsigned())
    }
}
impl std::error::Error for HResultError {}

pub fn privilege() -> Privilege {
    elevation::privilege()
}

pub fn elevate(arguments: &str) -> Result<(), NativeExit> {
    elevation::elevate(arguments)
}

pub fn register(language: u16, action: Registration) -> Result<(), NativeExit> {
    registration::register(language, action)
}

pub fn saved_language() -> u16 {
    registration::saved_language()
}

pub fn desktop_state() -> DesktopState {
    desktop::state()
}

pub fn start_desktop_server(root: &std::path::Path) -> Result<(), HResultError> {
    desktop::start(root)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_invalid_registration_and_desktop_paths_before_system_effects() {
        use std::{
            os::windows::ffi::OsStringExt,
            path::{Path, PathBuf},
        };
        use windows_sys::Win32::Foundation::E_INVALIDARG;
        for action in [
            Registration::Install,
            Registration::Uninstall { clean_legacy: true },
        ] {
            assert_eq!(register(0x0409, action).unwrap_err().to_string(), "1");
        }
        let nul = PathBuf::from(std::ffi::OsString::from_wide(&[67, 58, 92, 0, 120]));
        for path in [Path::new(""), &nul] {
            assert_eq!(start_desktop_server(path), Err(HResultError(E_INVALIDARG)));
        }
        assert!(elevate("invalid\0argument").is_err());
        assert!(NativeExit::check(0).is_ok());
        assert_eq!(NativeExit::check(-7).unwrap_err().to_string(), "-7");
        assert_eq!(HResultError(E_INVALIDARG).to_string(), "HRESULT 0x80070057");
    }

    #[test]
    fn saved_profile_is_supported_and_desktop_query_does_not_modify_system() {
        let saved = saved_language();
        assert!([0x0804, 0x0404, 0x0c04, 0x1404, 0x1004].contains(&saved));
        let _ = privilege();
        let _ = desktop_state();
    }
}
