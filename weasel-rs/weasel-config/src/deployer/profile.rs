use std::io;
use std::path::{Path, PathBuf};
use weasel_platform::{registry::CurrentUserKey, system::user_ui_language};

use super::Settings;
pub use weasel_core::UiLanguage;

fn distribution_version() -> &'static str {
    include_str!("../../../../VERSION").trim()
}

#[cfg(feature = "deploy-cli")]
pub fn version() -> &'static str {
    option_env!("WEASEL_BUILD_VERSION").unwrap_or_else(distribution_version)
}

pub(crate) fn user_dir() -> io::Result<PathBuf> {
    if let Ok(Some(path)) = CurrentUserKey::new(r"Software\Rime\Weasel")?.read_os("RimeUserDir")
        && !path.is_empty()
    {
        return Ok(path.into());
    }
    Ok(PathBuf::from(
        std::env::var_os("APPDATA")
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "APPDATA is not set"))?,
    )
    .join("Rime"))
}

pub(crate) fn program_dir() -> io::Result<PathBuf> {
    std::env::current_exe()?
        .parent()
        .map(Path::to_owned)
        .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
}

pub(crate) fn log_dir() -> io::Result<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os("TEMP")
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "TEMP is not set"))?,
    )
    .join("rime.weasel"))
}

pub struct Profile {
    shared: String,
    user: String,
    log: String,
    name: &'static str,
}

impl Profile {
    pub fn installed() -> io::Result<Self> {
        let shared = program_dir()?.join("data");
        if !shared.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("Weasel's data directory is missing: {}", shared.display()),
            ));
        }
        let user = user_dir()?;
        let log = log_dir()?;
        let name = match user_ui_language() {
            0x0404 | 0x0804 | 0x0c04 | 0x1004 | 0x1404 => "小狼毫",
            _ => "Weasel",
        };
        Self::new(&shared, &user, &log, name)
    }

    pub fn new(shared: &Path, user: &Path, log: &Path, name: &'static str) -> io::Result<Self> {
        let utf8 = |path: &Path| {
            path.to_str().map(str::to_owned).ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "librime requires UTF-8 paths")
            })
        };
        Ok(Self {
            shared: utf8(shared)?,
            user: utf8(user)?,
            log: utf8(log)?,
            name,
        })
    }

    pub fn settings(&self) -> io::Result<Settings<'_>> {
        std::fs::create_dir_all(&self.user)?;
        std::fs::create_dir_all(&self.log)?;
        Ok(Settings {
            shared_data_dir: &self.shared,
            user_data_dir: &self.user,
            log_dir: &self.log,
            distribution_name: self.name,
            distribution_code_name: "Weasel",
            // Unlike the EXE identity, this governs librime's installation metadata.
            distribution_version: distribution_version(),
            app_name: "rime.weasel",
        })
    }
}

/// Reads the optional UI locale override, then Weasel's existing language
/// preference, then the Windows display language. Does not update the profile.
pub fn ui_language() -> UiLanguage {
    crate::preferences::effective_display_language()
}
