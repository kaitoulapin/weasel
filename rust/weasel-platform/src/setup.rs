//! Safe adapters for the C++ registration and elevation library.
// Inline wrappers keep native references at the consumer that links the archive.

#[allow(
    unsafe_code,
    reason = "CXX trusted native declarations; generated glue only"
)]
#[cxx::bridge(namespace = "weasel::native_setup")]
mod bridge {
    unsafe extern "C++" {
        include!("setup.h");
        fn is_admin() -> i32;
        fn elevate(arguments: &[u16]) -> i32;
        fn register_profile(language: u16, installing: bool, clean_legacy: bool) -> i32;
        fn saved_language() -> u16;
        fn desktop_status_code() -> i32;
        fn start_desktop_server(root: &[u16]) -> i32;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Privilege {
    Standard,
    Administrator,
    Unknown,
}

impl Privilege {
    fn from_native(value: i32) -> Self {
        match value {
            0 => Self::Standard,
            1 => Self::Administrator,
            _ => Self::Unknown,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DesktopState {
    Ordinary,
    Elevated,
    DifferentUser,
    NoShell,
    QueryFailed,
}

impl DesktopState {
    fn from_native(value: i32) -> Self {
        match value {
            0 => Self::Ordinary,
            1 => Self::Elevated,
            -2 => Self::DifferentUser,
            -3 => Self::NoShell,
            _ => Self::QueryFailed,
        }
    }
}

/// Valid registration actions, rather than two independent ABI flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Registration {
    Install,
    Uninstall { clean_legacy: bool },
}

impl Registration {
    fn native_flags(self) -> (bool, bool) {
        match self {
            Self::Install => (true, false),
            Self::Uninstall { clean_legacy } => (false, clean_legacy),
        }
    }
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

impl HResultError {
    fn check(code: i32) -> Result<(), Self> {
        if code < 0 { Err(Self(code)) } else { Ok(()) }
    }
}

impl std::fmt::Display for HResultError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "HRESULT 0x{:08X}", self.0.cast_unsigned())
    }
}
impl std::error::Error for HResultError {}

#[inline]
pub fn privilege() -> Privilege {
    Privilege::from_native(bridge::is_admin())
}

#[inline]
pub fn elevate(arguments: &str) -> Result<(), NativeExit> {
    let arguments: Vec<u16> = arguments.encode_utf16().collect();
    if arguments.contains(&0) {
        return NativeExit::check(1);
    }
    NativeExit::check(bridge::elevate(&arguments))
}

#[inline]
pub fn register(language: u16, action: Registration) -> Result<(), NativeExit> {
    let (installing, clean_legacy) = action.native_flags();
    NativeExit::check(bridge::register_profile(language, installing, clean_legacy))
}

#[inline]
pub fn saved_language() -> u16 {
    bridge::saved_language()
}

#[inline]
pub fn desktop_state() -> DesktopState {
    DesktopState::from_native(bridge::desktop_status_code())
}

#[inline]
pub fn start_desktop_server(root: &std::path::Path) -> Result<(), HResultError> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::E_INVALIDARG;
    if !root.is_absolute() {
        return Err(HResultError(E_INVALIDARG));
    }
    let root: Vec<u16> = root.as_os_str().encode_wide().collect();
    if root.contains(&0) {
        return Err(HResultError(E_INVALIDARG));
    }
    HResultError::check(bridge::start_desktop_server(&root))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_statuses_are_lifted_without_losing_failure_codes() {
        assert_eq!(Privilege::from_native(0), Privilege::Standard);
        assert_eq!(Privilege::from_native(1), Privilege::Administrator);
        assert_eq!(Privilege::from_native(-1), Privilege::Unknown);
        for (raw, expected) in [
            (-3, DesktopState::NoShell),
            (-2, DesktopState::DifferentUser),
            (-1, DesktopState::QueryFailed),
            (0, DesktopState::Ordinary),
            (1, DesktopState::Elevated),
            (42, DesktopState::QueryFailed),
        ] {
            assert_eq!(DesktopState::from_native(raw), expected);
        }
        assert_eq!(Registration::Install.native_flags(), (true, false));
        assert_eq!(
            Registration::Uninstall { clean_legacy: true }.native_flags(),
            (false, true)
        );
        assert_eq!(
            Registration::Uninstall {
                clean_legacy: false
            }
            .native_flags(),
            (false, false)
        );
        assert!(NativeExit::check(0).is_ok());
        assert_eq!(NativeExit::check(-7).unwrap_err().to_string(), "-7");
        assert!(HResultError::check(1).is_ok());
        assert_eq!(
            HResultError::check(windows_sys::Win32::Foundation::E_INVALIDARG)
                .unwrap_err()
                .to_string(),
            "HRESULT 0x80070057"
        );
    }
}
