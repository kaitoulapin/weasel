use std::io;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
use windows_sys::Win32::System::WindowsProgramming::GetUserNameW;
use windows_sys::w;

use super::Settings;
pub use weasel_core::UiLanguage;
use weasel_core::resolve_ui_language;

fn distribution_version() -> &'static str {
    include_str!("../../../../VERSION").trim()
}

#[cfg(feature = "deploy-cli")]
pub fn version() -> &'static str {
    option_env!("WEASEL_BUILD_VERSION").unwrap_or_else(distribution_version)
}

pub fn pipe_name() -> io::Result<Vec<u16>> {
    // UNLEN (256) plus the terminator, as required by GetUserNameW.
    let mut username = [0u16; 257];
    let mut len = 257;
    // SAFETY: the buffer is writable for the supplied UTF-16 unit count.
    if unsafe { GetUserNameW(username.as_mut_ptr(), &mut len) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(r"\\.\pipe\"
        .encode_utf16()
        .chain(username.into_iter().take_while(|unit| *unit != 0))
        .chain(r"\WeaselNamedPipe".encode_utf16())
        .collect())
}

pub(crate) fn user_dir() -> io::Result<PathBuf> {
    let mut units = [0u16; 260];
    let mut bytes = 520;
    // SAFETY: the registry names are terminated literals; the buffer and
    // byte count refer to live storage. Only read the current user's value.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Rime\Weasel"),
            w!("RimeUserDir"),
            RRF_RT_REG_SZ,
            null_mut(),
            units.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if status == ERROR_SUCCESS && units[0] != 0 {
        use std::os::windows::ffi::OsStringExt;
        let len = units
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(units.len());
        return Ok(std::ffi::OsString::from_wide(&units[..len]).into());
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
        // SAFETY: this Win32 function takes no pointers.
        let name = match unsafe { GetUserDefaultUILanguage() } {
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
    if let Some(language) = std::env::var("WEASEL_CONFIG_UI_LANG")
        .ok()
        .and_then(|tag| UiLanguage::from_tag(&tag))
    {
        return language;
    }
    let mut units = [0u16; 4];
    let mut bytes = std::mem::size_of_val(&units) as u32;
    // SAFETY: the names are terminated, and the buffer and byte count cover
    // the complete three-letter registry value plus its terminator.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Rime\Weasel"),
            w!("Language"),
            RRF_RT_REG_SZ,
            null_mut(),
            units.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    let preference = if status == ERROR_SUCCESS && bytes == 8 {
        String::from_utf16(&units[..3]).ok()
    } else {
        None
    };
    // SAFETY: this Win32 function takes no pointers and has no side effects.
    resolve_ui_language(preference.as_deref(), unsafe { GetUserDefaultUILanguage() })
}
