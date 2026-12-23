//! User preferences stored in the existing Weasel HKCU key. These operations
//! never register a text service or change the Windows display language.

use std::io;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;

use weasel_core::{UiLanguage, resolve_ui_language};
use windows_sys::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS, ERROR_UNSUPPORTED_TYPE,
};
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW,
    RegSetKeyValueW,
};

use crate::deployer::{process::Exclusive, profile};

const USER_DIR: &str = "RimeUserDir";
const LANGUAGE: &str = "Language";
const CHECK_FOR_UPDATES: &str = "CheckForUpdates";
const UPDATE_CHANNEL: &str = "UpdateChannel";
const INPUT_TOGGLE: &str = "ToggleImeOnOpenClose";

struct PreferenceKey {
    subkey: Vec<u16>,
}

#[allow(unsafe_code, reason = "registry read/write adapter")]
impl PreferenceKey {
    fn new(subkey: &str) -> Self {
        Self {
            subkey: wide(subkey),
        }
    }

    fn installed() -> Self {
        Self::new(r"Software\Rime\Weasel")
    }

    fn read(&self, name: &str) -> io::Result<Option<String>> {
        let name = wide(name);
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
                String::from_utf16(&units[..len])
                    .map(Some)
                    .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
            }
            error => Err(io::Error::from_raw_os_error(error.cast_signed())),
        }
    }

    fn read_dword(&self, name: &str) -> io::Result<Option<u32>> {
        let name = wide(name);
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

    fn write(&self, name: &str, value: &str) -> io::Result<()> {
        let name = wide(name);
        let value = wide(value);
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

    fn reset(&self, name: &str) -> io::Result<()> {
        let name = wide(name);
        // SAFETY: both UTF-16 names are terminated and live. Delete only the
        // named value, never the rest of the key or any user files.
        let status =
            unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, self.subkey.as_ptr(), name.as_ptr()) };
        match status {
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(()),
            error => status_result(error),
        }
    }
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

fn status_result(status: u32) -> io::Result<()> {
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(status.cast_signed()))
    }
}

fn validate_user_dir(path: &Path) -> io::Result<&str> {
    let invalid = |message| io::Error::new(io::ErrorKind::InvalidInput, message);
    let value = path
        .to_str()
        .ok_or_else(|| invalid("librime requires a Unicode path"))?;
    if !path.is_absolute() || value.contains('\0') {
        return Err(invalid("user directory must be an absolute Windows path"));
    }
    // The existing native Weasel directory reader uses a MAX_PATH buffer.
    if value.encode_utf16().count() >= 260 {
        return Err(invalid(
            "user directory exceeds the native Weasel path limit",
        ));
    }
    match path.metadata() {
        Ok(metadata) if !metadata.is_dir() => Err(invalid("user directory points to a file")),
        Ok(_) => Ok(value),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(value),
        Err(error) => Err(error),
    }
}

fn language_code(language: UiLanguage) -> &'static str {
    match language {
        UiLanguage::English => "eng",
        UiLanguage::SimplifiedChinese => "chs",
        UiLanguage::TraditionalChinese => "cht",
        UiLanguage::Japanese => "jpn",
        UiLanguage::Korean => "kor",
    }
}

fn language_from_code(value: &str) -> Option<UiLanguage> {
    [
        UiLanguage::English,
        UiLanguage::SimplifiedChinese,
        UiLanguage::TraditionalChinese,
        UiLanguage::Japanese,
        UiLanguage::Korean,
    ]
    .into_iter()
    .find(|&language| language_code(language) == value)
}

fn exclusive() -> io::Result<Exclusive> {
    Exclusive::acquire()?.ok_or_else(|| io::Error::other("another Weasel deployer is running"))
}

/// Returns the effective user directory, without creating it.
pub fn user_dir() -> io::Result<PathBuf> {
    profile::user_dir()
}

/// Store a custom user directory. Does not move, copy or create user data.
/// Restart WeaselServer before using the changed directory.
pub fn set_user_dir(path: &Path) -> io::Result<()> {
    let value = validate_user_dir(path)?;
    let _exclusive = exclusive()?;
    PreferenceKey::installed().write(USER_DIR, value)
}

/// Restore the default APPDATA directory without deleting any files.
/// Restart WeaselServer before using the changed directory.
pub fn reset_user_dir() -> io::Result<()> {
    let _exclusive = exclusive()?;
    PreferenceKey::installed().reset(USER_DIR)
}

/// Returns the saved language, or None when following Windows.
pub fn display_language() -> io::Result<Option<UiLanguage>> {
    Ok(PreferenceKey::installed()
        .read(LANGUAGE)?
        .as_deref()
        .and_then(language_from_code))
}

/// Store the selected display language, or reset to follow Windows.
/// Native menus read this preference when opened; initialized UI components
/// use it on restart.
pub fn set_display_language(language: Option<UiLanguage>) -> io::Result<()> {
    let key = PreferenceKey::installed();
    match language {
        Some(language) => key.write(LANGUAGE, language_code(language)),
        None => key.reset(LANGUAGE),
    }
}

fn read_update_checks(key: &PreferenceKey) -> io::Result<bool> {
    match key.read(CHECK_FOR_UPDATES) {
        // WinSparkle only enables its scheduler after consent is recorded.
        Ok(value) => Ok(value.as_deref() == Some("1")),
        // Older Inno packages wrote DWORD. Read the saved preference without
        // modifying the registry; the setter always writes WinSparkle's string.
        Err(error) if error.raw_os_error() == Some(ERROR_UNSUPPORTED_TYPE.cast_signed()) => {
            match key.read_dword(CHECK_FOR_UPDATES) {
                Ok(value) => Ok(value.is_some_and(|value| value != 0)),
                Err(error)
                    if error.raw_os_error() == Some(ERROR_UNSUPPORTED_TYPE.cast_signed()) =>
                {
                    Ok(false)
                }
                Err(error) => Err(error),
            }
        }
        Err(error) => Err(error),
    }
}

fn write_update_checks(key: &PreferenceKey, enabled: bool) -> io::Result<()> {
    key.write(CHECK_FOR_UPDATES, if enabled { "1" } else { "0" })
}

/// Returns the saved automatic update preference, not the running scheduler's
/// status. An unset value has not granted permission to check automatically.
pub fn automatic_update_checks() -> io::Result<bool> {
    read_update_checks(&PreferenceKey::new(r"Software\Rime\Weasel\Updates"))
}

/// Save the WinSparkle preference without starting an update or restarting
/// WeaselServer. Restart the service to ensure the scheduler observes it.
pub fn set_automatic_update_checks(enabled: bool) -> io::Result<()> {
    write_update_checks(
        &PreferenceKey::new(r"Software\Rime\Weasel\Updates"),
        enabled,
    )
}

/// Upstream manual update feed selection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UpdateChannel {
    /// Stable releases (the upstream default).
    #[default]
    Release,
    /// Testing builds.
    Testing,
}

impl UpdateChannel {
    fn from_registry(value: Option<&str>) -> Self {
        // Match WeaselServerApp::check_update: only "testing" selects the
        // testing feed; every other value uses the release feed.
        if value == Some("testing") {
            Self::Testing
        } else {
            Self::Release
        }
    }

    /// Stable CLI name and existing registry value.
    pub fn name(self) -> &'static str {
        match self {
            Self::Release => "release",
            Self::Testing => "testing",
        }
    }
}

fn read_update_channel(key: &PreferenceKey) -> io::Result<UpdateChannel> {
    match key.read(UPDATE_CHANNEL) {
        Ok(value) => Ok(UpdateChannel::from_registry(value.as_deref())),
        Err(error) if error.raw_os_error() == Some(ERROR_UNSUPPORTED_TYPE.cast_signed()) => {
            Ok(UpdateChannel::Release)
        }
        Err(error) => Err(error),
    }
}

/// Return the selected manual update channel without starting a check.
pub fn update_channel() -> io::Result<UpdateChannel> {
    read_update_channel(&PreferenceKey::installed())
}

/// Store the existing upstream feed preference. Server reads the value on
/// the next manual check for updates.
pub fn set_update_channel(channel: UpdateChannel) -> io::Result<()> {
    PreferenceKey::installed().write(UPDATE_CHANNEL, channel.name())
}

/// Behavior on a Windows TSF keyboard open/close event (usually Ctrl+Space).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InputToggleMode {
    /// Keep TSF open and toggle Rime's ASCII mode, the upstream default.
    #[default]
    Ascii,
    /// Open or close the TSF keyboard; a closed IME passes keys to the host.
    Ime,
}

impl InputToggleMode {
    fn from_registry(value: Option<&str>) -> Self {
        // Match WeaselTSF::OnSetThreadFocus exactly: only "yes" enables
        // physical keyboard open/close; all other values use ASCII mode.
        if value == Some("yes") {
            Self::Ime
        } else {
            Self::Ascii
        }
    }

    fn registry_value(self) -> &'static str {
        match self {
            Self::Ascii => "no",
            Self::Ime => "yes",
        }
    }

    /// Stable CLI name, independent of the registry's yes/no encoding.
    pub fn name(self) -> &'static str {
        match self {
            Self::Ascii => "ascii",
            Self::Ime => "ime",
        }
    }
}

fn read_input_toggle(key: &PreferenceKey) -> io::Result<InputToggleMode> {
    match key.read(INPUT_TOGGLE) {
        Ok(value) => Ok(InputToggleMode::from_registry(value.as_deref())),
        Err(error) if error.raw_os_error() == Some(ERROR_UNSUPPORTED_TYPE.cast_signed()) => {
            Ok(InputToggleMode::Ascii)
        }
        Err(error) => Err(error),
    }
}

/// Read the current user's TSF open/close preference without changing it.
pub fn input_toggle_mode() -> io::Result<InputToggleMode> {
    read_input_toggle(&PreferenceKey::installed())
}

/// Store the existing upstream yes/no setting. The TSF reads it again when
/// the input thread receives focus; no service restart or deployment is needed.
pub fn set_input_toggle_mode(mode: InputToggleMode) -> io::Result<()> {
    PreferenceKey::installed().write(INPUT_TOGGLE, mode.registry_value())
}

/// Resolve the actual UI locale, retaining the process-only diagnostic override.
#[allow(unsafe_code, reason = "read Windows UI language")]
pub fn effective_display_language() -> UiLanguage {
    if let Some(language) = std::env::var("WEASEL_CONFIG_UI_LANG")
        .ok()
        .and_then(|tag| UiLanguage::from_tag(&tag))
    {
        return language;
    }
    // Preserve the previous fallback for absent, invalid or unreadable preferences.
    display_language().ok().flatten().unwrap_or_else(|| {
        // SAFETY: this function has no pointers or side effects.
        resolve_ui_language(None, unsafe { GetUserDefaultUILanguage() })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Registry::RegDeleteTreeW;

    // A unique test-only key, never the real Weasel registry subtree.
    struct Fixture(PreferenceKey);
    #[allow(unsafe_code, reason = "delete isolated registry fixture")]
    impl Drop for Fixture {
        fn drop(&mut self) {
            // SAFETY: this exact path was uniquely allocated by the test.
            unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, self.0.subkey.as_ptr()) };
        }
    }

    #[test]
    fn registry_preferences_roundtrip_independently() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let fixture = Fixture(PreferenceKey::new(&format!(
            r"Software\WeaselConfigTest-{}-{nonce}",
            std::process::id()
        )));
        let key = &fixture.0;
        assert_eq!(key.read(USER_DIR).unwrap(), None);
        key.reset(USER_DIR).unwrap();
        let directory = r"C:\测试\Rime data";
        key.write(USER_DIR, directory).unwrap();
        for language in [
            UiLanguage::English,
            UiLanguage::SimplifiedChinese,
            UiLanguage::TraditionalChinese,
            UiLanguage::Japanese,
            UiLanguage::Korean,
        ] {
            key.write(LANGUAGE, language_code(language)).unwrap();
            assert_eq!(
                key.read(LANGUAGE)
                    .unwrap()
                    .as_deref()
                    .and_then(language_from_code),
                Some(language)
            );
            assert_eq!(key.read(USER_DIR).unwrap().as_deref(), Some(directory));
        }
        key.reset(USER_DIR).unwrap();
        assert_eq!(key.read(USER_DIR).unwrap(), None);
        assert_eq!(key.read(LANGUAGE).unwrap().as_deref(), Some("kor"));
        key.reset(LANGUAGE).unwrap();
        key.reset(LANGUAGE).unwrap();
        assert_eq!(key.read(LANGUAGE).unwrap(), None);
    }

    #[test]
    #[allow(unsafe_code, reason = "seed isolated legacy DWORD registry fixture")]
    fn update_preference_roundtrip_uses_winsparkle_strings_and_reads_legacy_dword() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let fixture = Fixture(PreferenceKey::new(&format!(
            r"Software\WeaselConfigTest-update-{}-{nonce}",
            std::process::id()
        )));
        let key = &fixture.0;
        assert!(!read_update_checks(key).unwrap());
        let name = wide(CHECK_FOR_UPDATES);
        let legacy = 1u32;
        // SAFETY: this exclusively owned fixture key and value are valid, and
        // the byte count describes a single DWORD.
        status_result(unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.subkey.as_ptr(),
                name.as_ptr(),
                windows_sys::Win32::System::Registry::REG_DWORD,
                (&legacy as *const u32).cast(),
                4,
            )
        })
        .unwrap();
        assert!(read_update_checks(key).unwrap());
        assert_eq!(key.read_dword(CHECK_FOR_UPDATES).unwrap(), Some(1));
        for enabled in [false, true] {
            write_update_checks(key, enabled).unwrap();
            assert_eq!(read_update_checks(key).unwrap(), enabled);
            assert_eq!(
                key.read(CHECK_FOR_UPDATES).unwrap().as_deref(),
                Some(if enabled { "1" } else { "0" })
            );
        }
    }

    #[test]
    fn update_channel_matches_native_defaults_and_registry_values() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let fixture = Fixture(PreferenceKey::new(&format!(
            r"Software\WeaselConfigTest-channel-{}-{nonce}",
            std::process::id()
        )));
        let key = &fixture.0;
        assert_eq!(read_update_channel(key).unwrap(), UpdateChannel::Release);
        for channel in [UpdateChannel::Testing, UpdateChannel::Release] {
            key.write(UPDATE_CHANNEL, channel.name()).unwrap();
            assert_eq!(read_update_channel(key).unwrap(), channel);
        }
        for invalid in ["TESTING", "", "beta", "invalid"] {
            key.write(UPDATE_CHANNEL, invalid).unwrap();
            assert_eq!(read_update_channel(key).unwrap(), UpdateChannel::Release);
        }
        key.reset(UPDATE_CHANNEL).unwrap();
        assert_eq!(read_update_channel(key).unwrap(), UpdateChannel::Release);
    }

    #[test]
    fn input_toggle_matches_native_defaults_and_registry_values() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let fixture = Fixture(PreferenceKey::new(&format!(
            r"Software\WeaselConfigTest-toggle-{}-{nonce}",
            std::process::id()
        )));
        let key = &fixture.0;
        assert_eq!(read_input_toggle(key).unwrap(), InputToggleMode::Ascii);
        for mode in [InputToggleMode::Ime, InputToggleMode::Ascii] {
            key.write(INPUT_TOGGLE, mode.registry_value()).unwrap();
            assert_eq!(read_input_toggle(key).unwrap(), mode);
        }
        for invalid in ["YES", "true", "", "invalid"] {
            key.write(INPUT_TOGGLE, invalid).unwrap();
            assert_eq!(read_input_toggle(key).unwrap(), InputToggleMode::Ascii);
        }
        key.reset(INPUT_TOGGLE).unwrap();
        assert_eq!(read_input_toggle(key).unwrap(), InputToggleMode::Ascii);
    }

    #[test]
    fn validates_paths_without_creating_or_moving_data() {
        let temp = tempfile::tempdir().unwrap();
        let missing = temp.path().join("new user data");
        assert_eq!(
            validate_user_dir(&missing).unwrap(),
            missing.to_str().unwrap()
        );
        assert!(!missing.exists());
        let file = temp.path().join("file");
        std::fs::write(&file, b"fixture").unwrap();
        assert!(validate_user_dir(&file).is_err());
        assert!(validate_user_dir(Path::new("relative")).is_err());
        assert!(validate_user_dir(Path::new(r"C:relative")).is_err());
        let long = format!(r"C:\{}", "x".repeat(260));
        assert!(validate_user_dir(Path::new(&long)).is_err());
        assert!(validate_user_dir(Path::new("C:\\bad\0path")).is_err());
    }
}
