//! Lifecycle of an extracted distribution. Native TSF setup requests elevation;
//! deployment and the server remain in the same desktop user's session.

use std::{
    fs, io,
    os::windows::{ffi::OsStringExt, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
    ptr::null_mut,
};

use weasel_config::{
    Config,
    language_profile::{self, ProfileOperation},
    preferences,
};
use windows_sys::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS},
        Globalization::GetUserDefaultUILanguage,
        System::{
            Registry::{
                HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RRF_SUBKEY_WOW6432KEY, RRF_SUBKEY_WOW6464KEY,
                RegGetValueW,
            },
            SystemInformation::{IMAGE_FILE_MACHINE_AMD64, OSVERSIONINFOW},
            Threading::{CREATE_NO_WINDOW, GetCurrentProcess, IsWow64Process2},
        },
    },
    w,
};

use super::{
    Result,
    profile::ProfileLanguage,
    setup::{SetupCommand, is_admin},
};

#[allow(unsafe_code, reason = "native registry lookup")]
fn registered_root(view: u32) -> io::Result<Option<PathBuf>> {
    let mut units = [0u16; 32768];
    let mut bytes = u32::try_from(std::mem::size_of_val(&units)).expect("registry buffer size");
    // SAFETY: key/value names are terminated literals; the buffer and size
    // remain writable throughout this read-only registry query.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!(r"Software\Rime\Weasel"),
            w!("WeaselRoot"),
            RRF_RT_REG_SZ | view,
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

fn same_directory(left: &Path, right: &Path) -> bool {
    // Canonicalize the existing directories so aliases and trailing
    // separators do not make the same installation look different.
    matches!((fs::canonicalize(left), fs::canonicalize(right)),
        (Ok(left), Ok(right)) if left == right)
}

fn check_root(root: &Path, registered: Option<&Path>, uninstall: bool) -> Result<()> {
    match registered {
        Some(path) if !same_directory(root, path) => Err(format!(
            "Weasel is registered at '{}'. Unregister that copy first; this operation will not modify it.",
            path.display()
        ).into()),
        None if uninstall => Err("this portable copy is not registered".into()),
        _ => Ok(()),
    }
}

fn check_registration(root: &Path, uninstall: bool) -> Result<bool> {
    let roots = [
        registered_root(RRF_SUBKEY_WOW6432KEY)?,
        registered_root(RRF_SUBKEY_WOW6464KEY)?,
    ];
    for path in roots.iter().flatten() {
        check_root(root, Some(path), uninstall)?;
    }
    let registered = roots.iter().any(Option::is_some);
    if !registered {
        check_root(root, None, uninstall)?;
    }
    Ok(registered)
}

#[link(name = "ntdll")]
#[allow(unsafe_code, reason = "RtlGetVersion native declaration")]
unsafe extern "system" {
    fn RtlGetVersion(version: *mut OSVERSIONINFOW) -> i32;
}

#[allow(unsafe_code, reason = "Win32 OS and architecture queries")]
fn check_platform() -> Result<()> {
    let mut process_machine = 0;
    let mut native_machine = 0;
    // SAFETY: the pseudo-handle is always valid and both outputs are writable.
    if unsafe {
        IsWow64Process2(
            GetCurrentProcess(),
            &mut process_machine,
            &mut native_machine,
        )
    } == 0
    {
        return Err(io::Error::last_os_error().into());
    }
    if !cfg!(target_arch = "x86_64") || native_machine != IMAGE_FILE_MACHINE_AMD64 {
        return Err("the portable distribution requires native x64 Windows".into());
    }
    let mut version = OSVERSIONINFOW {
        dwOSVersionInfoSize: u32::try_from(std::mem::size_of::<OSVERSIONINFOW>())
            .expect("version structure size"),
        ..Default::default()
    };
    // SAFETY: the structure is initialized with its size; unlike GetVersionEx,
    // RtlGetVersion reports the actual OS rather than manifest compatibility.
    if unsafe { RtlGetVersion(&mut version) } < 0 {
        return Err("could not determine Windows version".into());
    }
    if (
        version.dwMajorVersion,
        version.dwMinorVersion,
        version.dwBuildNumber,
    ) < (10, 0, 18362)
    {
        return Err("the portable distribution requires Windows 10 version 1903 or later".into());
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ServerToken {
    Current,
    Desktop,
}

#[allow(unsafe_code, reason = "portable native desktop token and launch ABI")]
unsafe extern "C" {
    fn weasel_portable_desktop_state() -> i32;
    fn weasel_portable_start_server(root: *const u16) -> i32;
}

fn select_server_token(admin: i32, desktop: i32) -> Result<ServerToken> {
    match (admin, desktop) {
        (_, -2) => Err("run the portable script as the signed-in desktop user, not a different administrator account".into()),
        (0, 0 | 1 | -3) | (1, 1) => Ok(ServerToken::Current),
        (1, 0) => Ok(ServerToken::Desktop),
        (1, -3) => Err("cannot verify the desktop user of this elevated process".into()),
        _ => Err("could not determine the current desktop user's token".into()),
    }
}

#[allow(unsafe_code, reason = "native desktop token query")]
fn desktop_user_token() -> Result<ServerToken> {
    // SAFETY: both native queries inspect tokens and retain no handles.
    select_server_token(is_admin(), unsafe { weasel_portable_desktop_state() })
}

// The UAC child must also be checked; a credential prompt can start it as a
// different administrator. Reject before touching that account's preferences.
pub(super) fn verify_setup_user() -> Result<()> {
    desktop_user_token().map(|_| ())
}

fn root(elevated: bool) -> Result<(PathBuf, ServerToken)> {
    if elevated {
        return Err("run the portable script directly, not as an elevated setup child".into());
    }
    let token = desktop_user_token()?;
    let root = std::env::current_exe()?
        .parent()
        .ok_or("missing executable directory")?
        .to_owned();
    check_platform()?;
    Ok((root, token))
}

pub(super) fn check(elevated: bool) -> Result<i32> {
    root(elevated)?;
    Ok(0)
}

pub(super) fn stop(elevated: bool) -> Result<i32> {
    let (root, _) = root(elevated)?;
    stop_server(&root)?;
    Ok(0)
}

fn profile_from_tag(tag: &str) -> Option<ProfileLanguage> {
    match tag.to_ascii_lowercase().as_str() {
        "zh-hans-cn" | "zh-cn" | "zh-hans" => Some(ProfileLanguage::Hans),
        "zh-hant-tw" | "zh-tw" | "zh-hant" => Some(ProfileLanguage::Hant),
        "zh-hant-hk" | "zh-hk" => Some(ProfileLanguage::Hongkong),
        "zh-hant-mo" | "zh-mo" => Some(ProfileLanguage::Macau),
        "zh-hans-sg" | "zh-sg" => Some(ProfileLanguage::Singapore),
        _ => None,
    }
}

#[allow(unsafe_code, reason = "Win32 UI language fallback")]
fn detect_profile() -> Result<ProfileLanguage> {
    let listing = language_profile::execute(ProfileOperation::List)?;
    if let Some(profile) = listing
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .find_map(|(tag, _)| profile_from_tag(tag))
    {
        return Ok(profile);
    }
    // SAFETY: this read-only Win32 function takes no pointers.
    Ok(match unsafe { GetUserDefaultUILanguage() } {
        0x0404 => ProfileLanguage::Hant,
        0x0c04 => ProfileLanguage::Hongkong,
        0x1404 => ProfileLanguage::Macau,
        0x1004 => ProfileLanguage::Singapore,
        _ => ProfileLanguage::Hans,
    })
}

fn server(root: &Path) -> Command {
    let mut command = Command::new(root.join("WeaselServer.exe"));
    command.current_dir(root).creation_flags(CREATE_NO_WINDOW);
    command
}

#[allow(unsafe_code, reason = "invoke desktop-user native launch adapter")]
fn start_server(root: &Path, token: ServerToken) -> Result<()> {
    if token == ServerToken::Desktop {
        use std::os::windows::ffi::OsStrExt;
        let root: Vec<u16> = root.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: the root is a terminated absolute path; the native function
        // rechecks the desktop SID and asks Explorer to launch only the sibling server.
        let hr = unsafe { weasel_portable_start_server(root.as_ptr()) };
        if hr < 0 {
            return Err(format!(
                "desktop-user WeaselServer launch failed (HRESULT 0x{:08X})",
                hr.cast_unsigned()
            )
            .into());
        }
    } else {
        server(root).spawn()?;
    }
    Ok(())
}

fn stop_server(root: &Path) -> Result<()> {
    // /quit only sends a shutdown message to this user's named pipe and exits.
    // It never starts the persistent server and does not need a lower token.
    let status = server(root).arg("/quit").status()?;
    if !status.success() {
        return Err(format!("could not stop WeaselServer ({status})").into());
    }
    // Match the normal installer: the quit request is asynchronous.
    std::thread::sleep(std::time::Duration::from_millis(500));
    Ok(())
}

pub(super) fn install(language: Option<ProfileLanguage>, elevated: bool) -> Result<i32> {
    let (root, token) = root(elevated)?;
    let registered = check_registration(&root, false)?;
    let language = match language {
        Some(language) => language,
        None => detect_profile()?,
    };
    language_profile::validate_setup_profile(language.into())?;
    for relative in [
        "weasel.dll",
        "weaselx64.dll",
        "WeaselServer.exe",
        "rime.dll",
        "data/default.yaml",
        "data/weasel.yaml",
    ] {
        if !root.join(relative).is_file() {
            return Err(format!("portable package is incomplete: missing {relative}").into());
        }
    }
    let data = root.join("userdata");
    // Preflight the local data directory before touching native registration.
    if data
        .to_str()
        .is_none_or(|path| path.encode_utf16().count() >= 260)
    {
        return Err("portable user directory exceeds the supported path length".into());
    }
    fs::create_dir_all(&data)?;
    if registered {
        stop_server(&root)?;
    }
    SetupCommand::Install { language }.execute(false, true)?;
    preferences::set_user_dir(&data)?;
    preferences::set_automatic_update_checks(false)?;
    Config.deploy()?;
    start_server(&root, token)?;
    println!("Weasel registered. User data: {}", data.display());
    Ok(0)
}

pub(super) fn uninstall(elevated: bool) -> Result<i32> {
    let (root, _) = root(elevated)?;
    check_registration(&root, true)?;
    let data = root.join("userdata");
    stop_server(&root)?;
    SetupCommand::Uninstall.execute(false, true)?;
    // Do not reset an alternative data directory that the user configured
    // after installation, and never delete any files in either location.
    let current = preferences::user_dir()?;
    if current == data || same_directory(&current, &data) {
        preferences::reset_user_dir()?;
    }
    println!(
        "Weasel unregistered. User files retained: {}",
        data.display()
    );
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Action, Cli};
    use clap::Parser;

    #[test]
    fn portable_server_token_preserves_the_desktop_identity() {
        for (admin, desktop, expected) in [
            (0, 0, ServerToken::Current), // normal UAC
            (1, 0, ServerToken::Desktop), // same account, manually elevated
            (1, 1, ServerToken::Current), // UAC disabled or elevated desktop
            (0, 1, ServerToken::Current),
            (0, -3, ServerToken::Current), // no shell, ordinary process
        ] {
            assert_eq!(select_server_token(admin, desktop).unwrap(), expected);
        }
        for (admin, desktop) in [(0, -2), (1, -2), (1, -3), (1, -1), (0, -1), (-1, 0)] {
            assert!(select_server_token(admin, desktop).is_err());
        }
    }

    #[test]
    #[ignore = "requires an interactive Explorer and an isolated dummy server"]
    fn desktop_broker_launches_test_server() {
        let root = PathBuf::from(std::env::var_os("WEASEL_TEST_SERVER_ROOT").unwrap());
        assert!(root.join("WeaselServer.exe").is_file());
        let marker = root.join("server-called.txt");
        assert!(!marker.exists());
        start_server(&root, ServerToken::Desktop).unwrap();
        for _ in 0..100 {
            if marker.is_file() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!("Explorer did not launch the isolated test server");
    }

    #[test]
    fn portable_platform_check_matches_native_ci_architecture() {
        // CI runs native x64, native ARM64, and x86 under WOW64.
        assert_eq!(check_platform().is_ok(), cfg!(target_arch = "x86_64"));
    }

    #[test]
    fn portable_root_guard_rejects_other_installations_and_unowned_uninstall() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        assert!(check_root(first.path(), None, false).is_ok());
        assert!(check_root(first.path(), None, true).is_err());
        assert!(check_root(first.path(), Some(first.path()), true).is_ok());
        assert!(check_root(first.path(), Some(second.path()), false).is_err());
        assert!(check_root(first.path(), Some(second.path()), true).is_err());
    }

    #[test]
    fn portable_commands_and_regional_profile_detection() {
        let cli = Cli::try_parse_from([
            "weasel-config",
            "setup",
            "portable-install",
            "--language",
            "singapore",
        ])
        .unwrap();
        assert!(matches!(
            cli.command,
            Action::Setup {
                command: SetupCommand::PortableInstall {
                    language: Some(ProfileLanguage::Singapore)
                },
                elevated: false,
                portable_context: false,
            }
        ));
        assert!(matches!(
            profile_from_tag("zh-Hans-SG"),
            Some(ProfileLanguage::Singapore)
        ));
        assert!(matches!(
            profile_from_tag("zh-Hant-HK"),
            Some(ProfileLanguage::Hongkong)
        ));
        assert!(profile_from_tag("en-US").is_none());
        assert!(Cli::try_parse_from(["weasel-config", "setup", "portable-uninstall"]).is_ok());
    }
}
