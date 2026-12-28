//! User preferences stored in the existing Weasel HKCU key. These operations
//! never register a text service or change the Windows display language.

use std::io;
use std::path::{Path, PathBuf};
use weasel_core::{UiLanguage, resolve_ui_language};
use weasel_platform::{
    registry::{CurrentUserKey as PreferenceKey, is_unsupported_type},
    system::user_ui_language,
};

use crate::deployer::{process::Exclusive, profile};

const USER_DIR: &str = "RimeUserDir";
const LANGUAGE: &str = "Language";
const CHECK_FOR_UPDATES: &str = "CheckForUpdates";
const UPDATE_CHANNEL: &str = "UpdateChannel";
const INPUT_TOGGLE: &str = "ToggleImeOnOpenClose";

fn installed_key() -> PreferenceKey {
    PreferenceKey::new(r"Software\Rime\Weasel").expect("valid static registry key")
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
    installed_key().write(USER_DIR, value)
}

/// Restore the default APPDATA directory without deleting any files.
/// Restart WeaselServer before using the changed directory.
pub fn reset_user_dir() -> io::Result<()> {
    let _exclusive = exclusive()?;
    installed_key().reset(USER_DIR)
}

/// Returns the saved language, or None when following Windows.
pub fn display_language() -> io::Result<Option<UiLanguage>> {
    Ok(installed_key()
        .read(LANGUAGE)?
        .as_deref()
        .and_then(language_from_code))
}

/// Store the selected display language, or reset to follow Windows.
/// Native menus read this preference when opened; initialized UI components
/// use it on restart.
pub fn set_display_language(language: Option<UiLanguage>) -> io::Result<()> {
    let key = installed_key();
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
        Err(error) if is_unsupported_type(&error) => match key.read_dword(CHECK_FOR_UPDATES) {
            Ok(value) => Ok(value.is_some_and(|value| value != 0)),
            Err(error) if is_unsupported_type(&error) => Ok(false),
            Err(error) => Err(error),
        },
        Err(error) => Err(error),
    }
}

fn write_update_checks(key: &PreferenceKey, enabled: bool) -> io::Result<()> {
    key.write(CHECK_FOR_UPDATES, if enabled { "1" } else { "0" })
}

/// Returns the saved automatic update preference, not the running scheduler's
/// status. An unset value has not granted permission to check automatically.
pub fn automatic_update_checks() -> io::Result<bool> {
    read_update_checks(&PreferenceKey::new(r"Software\Rime\Weasel\Updates")?)
}

/// Save the WinSparkle preference without starting an update or restarting
/// WeaselServer. Restart the service to ensure the scheduler observes it.
pub fn set_automatic_update_checks(enabled: bool) -> io::Result<()> {
    write_update_checks(
        &PreferenceKey::new(r"Software\Rime\Weasel\Updates")?,
        enabled,
    )
}

/// Rabbit manual update feed selection using the upstream registry values.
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
        Err(error) if is_unsupported_type(&error) => Ok(UpdateChannel::Release),
        Err(error) => Err(error),
    }
}

/// Return the selected manual update channel without starting a check.
pub fn update_channel() -> io::Result<UpdateChannel> {
    read_update_channel(&installed_key())
}

/// Store the existing feed preference. Server reads the value on
/// the next manual check for updates.
pub fn set_update_channel(channel: UpdateChannel) -> io::Result<()> {
    installed_key().write(UPDATE_CHANNEL, channel.name())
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
        Err(error) if is_unsupported_type(&error) => Ok(InputToggleMode::Ascii),
        Err(error) => Err(error),
    }
}

/// Read the current user's TSF open/close preference without changing it.
pub fn input_toggle_mode() -> io::Result<InputToggleMode> {
    read_input_toggle(&installed_key())
}

/// Store the existing upstream yes/no setting. The TSF reads it again when
/// the input thread receives focus; no service restart or deployment is needed.
pub fn set_input_toggle_mode(mode: InputToggleMode) -> io::Result<()> {
    installed_key().write(INPUT_TOGGLE, mode.registry_value())
}

/// Resolve the actual UI locale, retaining the process-only diagnostic override.
pub fn effective_display_language() -> UiLanguage {
    if let Some(language) = std::env::var("WEASEL_CONFIG_UI_LANG")
        .ok()
        .and_then(|tag| UiLanguage::from_tag(&tag))
    {
        return language;
    }
    // Preserve the previous fallback for absent, invalid or unreadable preferences.
    display_language()
        .ok()
        .flatten()
        .unwrap_or_else(|| resolve_ui_language(None, user_ui_language()))
}

#[cfg(test)]
mod tests {
    use super::*;

    // A unique test-only key, never the real Weasel registry subtree.
    struct Fixture(PreferenceKey);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = self.0.delete_tree();
        }
    }

    #[test]
    fn registry_preferences_roundtrip_independently() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let fixture = Fixture(
            PreferenceKey::new(&format!(
                r"Software\WeaselConfigTest-{}-{nonce}",
                std::process::id()
            ))
            .unwrap(),
        );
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
    fn update_preference_roundtrip_uses_winsparkle_strings_and_reads_legacy_dword() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let fixture = Fixture(
            PreferenceKey::new(&format!(
                r"Software\WeaselConfigTest-update-{}-{nonce}",
                std::process::id()
            ))
            .unwrap(),
        );
        let key = &fixture.0;
        assert!(!read_update_checks(key).unwrap());
        key.write_dword(CHECK_FOR_UPDATES, 1).unwrap();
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
        let fixture = Fixture(
            PreferenceKey::new(&format!(
                r"Software\WeaselConfigTest-channel-{}-{nonce}",
                std::process::id()
            ))
            .unwrap(),
        );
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
        let fixture = Fixture(
            PreferenceKey::new(&format!(
                r"Software\WeaselConfigTest-toggle-{}-{nonce}",
                std::process::id()
            ))
            .unwrap(),
        );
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
