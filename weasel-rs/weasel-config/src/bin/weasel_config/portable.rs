//! Lifecycle of an extracted distribution. Native TSF setup requests elevation;
//! deployment and the server remain in the same desktop user's session.

use std::{
    fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
};

use weasel_config::{
    Config,
    language_profile::{self, ProfileOperation},
    preferences,
};
use weasel_platform::{
    registry::{RegistryView, registered_root},
    setup::{self, DesktopState, Privilege},
    system,
};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

use super::{Result, bundle, profile::ProfileLanguage, setup::SetupCommand};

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
        registered_root(RegistryView::X86)?,
        registered_root(RegistryView::X64)?,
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

fn check_platform() -> Result<()> {
    if !system::native_package_arch_matches()? {
        return Err("the portable distribution must match the native Windows architecture".into());
    }
    let version = system::version()?;
    if cfg!(target_arch = "aarch64") && version < (10, 0, 26100) {
        return Err(
            "the ARM64 portable distribution requires Windows 11 version 24H2 or later".into(),
        );
    }
    if version < (10, 0, 18362) {
        return Err("the portable distribution requires Windows 10 version 1903 or later".into());
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ServerToken {
    Current,
    Desktop,
}

fn select_server_token(admin: Privilege, desktop: DesktopState) -> Result<ServerToken> {
    use DesktopState::*;
    use Privilege::*;
    match (admin, desktop) {
        (_, DifferentUser) => Err("run the portable script as the signed-in desktop user, not a different administrator account".into()),
        (Standard, Ordinary | Elevated | NoShell) | (Administrator, Elevated) => Ok(ServerToken::Current),
        (Administrator, Ordinary) => Ok(ServerToken::Desktop),
        (Administrator, NoShell) => Err("cannot verify the desktop user of this elevated process".into()),
        _ => Err("could not determine the current desktop user's token".into()),
    }
}

fn desktop_user_token() -> Result<ServerToken> {
    select_server_token(setup::privilege(), setup::desktop_state())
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

fn detect_profile() -> Result<ProfileLanguage> {
    let listing = language_profile::execute(ProfileOperation::List)?;
    if let Some(profile) = listing
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .find_map(|(tag, _)| profile_from_tag(tag))
    {
        return Ok(profile);
    }
    Ok(match system::user_ui_language() {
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

fn start_server(root: &Path, token: ServerToken) -> Result<()> {
    if token == ServerToken::Desktop {
        setup::start_desktop_server(root)
            .map_err(|error| format!("desktop-user WeaselServer launch failed ({error})"))?;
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
    let mut files = vec![
        "weasel.dll",
        "weaselx64.dll",
        "WeaselServer.exe",
        "rime.dll",
        "data/default.yaml",
        "data/weasel.yaml",
        "data/rabbit.yaml",
    ];
    if cfg!(target_arch = "aarch64") {
        files.extend(["weaselARM64.dll", "weaselARM64X.dll"]);
    }
    for relative in files {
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
    bundle::run(&root, bundle::Mode::Prune)?;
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
    bundle::run(&root, bundle::Mode::Retire)?;
    SetupCommand::Uninstall.execute(false, true)?;
    // Do not reset an alternative data directory that the user configured
    // after installation; the bundle helper never deletes either user data directory.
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
        use DesktopState::*;
        use Privilege::*;
        for (admin, desktop, expected) in [
            (Standard, Ordinary, ServerToken::Current),
            (Administrator, Ordinary, ServerToken::Desktop),
            (Administrator, Elevated, ServerToken::Current),
            (Standard, Elevated, ServerToken::Current),
            (Standard, NoShell, ServerToken::Current),
        ] {
            assert_eq!(select_server_token(admin, desktop).unwrap(), expected);
        }
        for (admin, desktop) in [
            (Standard, DifferentUser),
            (Administrator, DifferentUser),
            (Administrator, NoShell),
            (Administrator, QueryFailed),
            (Standard, QueryFailed),
            (Unknown, Ordinary),
        ] {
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
        let version = system::version().unwrap();
        let supported = system::native_package_arch_matches().unwrap()
            && version
                >= if cfg!(target_arch = "aarch64") {
                    (10, 0, 26100)
                } else {
                    (10, 0, 18362)
                };
        assert_eq!(check_platform().is_ok(), supported);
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
