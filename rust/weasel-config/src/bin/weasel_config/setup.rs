//! Native system TSF registration and elevation.

use clap::Subcommand;
use weasel_config::language_profile;

use super::{Result, portable, profile::ProfileLanguage};

#[derive(Subcommand)]
pub(super) enum SetupCommand {
    /// Install the native TSF components and select the Windows input profile.
    Install {
        #[arg(long, value_enum)]
        language: ProfileLanguage,
    },
    /// Unregister the text service and remove its system DLLs.
    Uninstall,
    /// Register this extracted copy and use its adjacent userdata directory.
    PortableInstall {
        #[arg(long, value_enum)]
        language: Option<ProfileLanguage>,
    },
    /// Unregister this extracted copy, retaining its user data.
    PortableUninstall,
    /// Read-only preflight for the relocation scripts.
    #[command(hide = true)]
    PortableCheck,
    /// Stop the portable server using the desktop user token.
    #[command(hide = true)]
    PortableStop,
}

unsafe extern "C" {
    pub(super) fn weasel_setup_is_admin() -> i32;
    fn weasel_setup_elevate(arguments: *const u16) -> i32;
    fn weasel_setup_register(language: u16, installing: i32, clean_legacy: i32) -> i32;
    fn weasel_setup_saved_language() -> u16;
}

impl ProfileLanguage {
    const fn native_name(self) -> &'static str {
        match self {
            Self::Hans => "hans",
            Self::Hant => "hant",
            Self::Hongkong => "hongkong",
            Self::Macau => "macau",
            Self::Singapore => "singapore",
        }
    }

    const fn langid(self) -> u16 {
        match self {
            Self::Hans => 0x0804,
            Self::Hant => 0x0404,
            Self::Hongkong => 0x0c04,
            Self::Macau => 0x1404,
            Self::Singapore => 0x1004,
        }
    }

    const fn from_langid(language: u16) -> Self {
        match language {
            0x0404 => Self::Hant,
            0x0c04 => Self::Hongkong,
            0x1404 => Self::Macau,
            0x1004 => Self::Singapore,
            _ => Self::Hans,
        }
    }
}

impl SetupCommand {
    fn elevated_arguments(&self, portable_context: bool) -> String {
        let options = if portable_context {
            "--elevated --portable-context"
        } else {
            "--elevated"
        };
        match self {
            Self::Install { language } => {
                format!(
                    "setup {options} install --language {}",
                    language.native_name()
                )
            }
            Self::Uninstall => format!("setup {options} uninstall"),
            Self::PortableInstall { .. }
            | Self::PortableUninstall
            | Self::PortableCheck
            | Self::PortableStop => {
                unreachable!("portable orchestration stays in the original user process")
            }
        }
    }

    pub(super) fn execute(&self, elevated: bool, portable_context: bool) -> Result<i32> {
        match self {
            Self::PortableInstall { language } => return portable::install(*language, elevated),
            Self::PortableUninstall => return portable::uninstall(elevated),
            Self::PortableCheck => return portable::check(elevated),
            Self::PortableStop => return portable::stop(elevated),
            _ => {}
        }
        if portable_context {
            portable::verify_setup_user()?;
        }
        if let Self::Install { language } = self {
            language_profile::validate_setup_profile((*language).into())?;
        }
        // SAFETY: the native function checks membership without retaining handles.
        match unsafe { weasel_setup_is_admin() } {
            1 => {}
            0 if !elevated => {
                let arguments: Vec<u16> = self
                    .elevated_arguments(portable_context)
                    .encode_utf16()
                    .chain([0])
                    .collect();
                // SAFETY: only a fixed, terminated command for this executable is passed.
                let code = unsafe { weasel_setup_elevate(arguments.as_ptr()) };
                if code != 0 {
                    return Err(format!("elevated text service setup failed ({code})").into());
                }
                if let Self::Install { language } = self {
                    language_profile::ensure_setup_profile((*language).into())?;
                }
                return Ok(0);
            }
            _ => return Err("administrator permission is required for text service setup".into()),
        }

        let code = match self {
            Self::Install { language } => {
                // SAFETY: validated LANGID and integer flags; the native boundary
                // balances COM and catches C++ exceptions.
                let code = unsafe { weasel_setup_register(language.langid(), 1, 0) };
                if code == 0 {
                    language_profile::execute_setup((*language).into(), false)?;
                    language_profile::ensure_setup_profile((*language).into())?;
                }
                code
            }
            Self::Uninstall => {
                // SAFETY: read-only native registry lookup with a fixed fallback.
                let language =
                    ProfileLanguage::from_langid(unsafe { weasel_setup_saved_language() });
                let cleanup = language_profile::execute_setup(language.into(), true);
                // SAFETY: native setup owns the system DLL and COM lifecycle.
                // Do not delete legacy IMM files unless its profile cleanup succeeded.
                let code = unsafe {
                    weasel_setup_register(language.langid(), 0, i32::from(cleanup.is_ok()))
                };
                cleanup?;
                code
            }
            Self::PortableInstall { .. }
            | Self::PortableUninstall
            | Self::PortableCheck
            | Self::PortableStop => {
                unreachable!("portable commands are dispatched above")
            }
        };
        if code != 0 {
            return Err(format!("native text service setup failed ({code})").into());
        }
        Ok(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Action, Cli};
    use clap::Parser;

    #[test]
    fn system_setup_dispatches_only_fixed_native_operations() {
        for (name, langid) in [
            ("hans", 0x0804),
            ("hant", 0x0404),
            ("hongkong", 0x0c04),
            ("macau", 0x1404),
            ("singapore", 0x1004),
        ] {
            let cli =
                Cli::try_parse_from(["weasel-config", "setup", "install", "--language", name])
                    .unwrap();
            let Action::Setup {
                command,
                elevated: false,
                portable_context: false,
            } = cli.command
            else {
                panic!("expected normal setup");
            };
            assert_eq!(
                command.elevated_arguments(false),
                format!("setup --elevated install --language {name}")
            );
            assert!(
                matches!(command, SetupCommand::Install { language } if language.langid() == langid)
            );
            assert_eq!(ProfileLanguage::from_langid(langid).native_name(), name);
        }
        let cli =
            Cli::try_parse_from(["weasel-config", "setup", "--elevated", "uninstall"]).unwrap();
        assert!(matches!(
            cli.command,
            Action::Setup {
                command: SetupCommand::Uninstall,
                elevated: true,
                portable_context: false,
            }
        ));
        assert_eq!(
            SetupCommand::Uninstall.elevated_arguments(true),
            "setup --elevated --portable-context uninstall"
        );
        let cli = Cli::try_parse_from([
            "weasel-config",
            "setup",
            "--elevated",
            "--portable-context",
            "uninstall",
        ])
        .unwrap();
        assert!(matches!(
            cli.command,
            Action::Setup {
                command: SetupCommand::Uninstall,
                elevated: true,
                portable_context: true
            }
        ));
        assert!(Cli::try_parse_from(["weasel-config", "setup", "install"]).is_err());
        assert!(
            Cli::try_parse_from(["weasel-config", "setup", "install", "--language", "unknown"])
                .is_err()
        );
    }
}
