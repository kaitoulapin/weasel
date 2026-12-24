//! Current-user preferences: directory, display locale, updates and TSF toggle.

use std::io::Write;
use std::path::PathBuf;

use clap::{Subcommand, ValueEnum};
use weasel_config::{UiLanguage, preferences};

use super::Result;

#[derive(Subcommand)]
pub(super) enum UserDirectory {
    /// Print the effective user directory.
    Get,
    /// Set an absolute user directory. Restart WeaselServer afterward; data is not moved.
    Set { path: PathBuf },
    /// Use the default APPDATA directory. Restart WeaselServer afterward.
    Reset,
}

#[derive(Subcommand)]
pub(super) enum UpdateCommand {
    /// Print the saved update preference (enabled or disabled).
    Status,
    /// Enable automatic update checks. Restart WeaselServer to apply.
    Enable,
    /// Disable automatic update checks. Restart WeaselServer to apply.
    Disable,
    /// Inspect or choose the channel used for manual update checks.
    Channel {
        #[command(subcommand)]
        command: UpdateChannelCommand,
    },
}

#[derive(Subcommand)]
pub(super) enum UpdateChannelCommand {
    /// Print release (the default) or testing.
    Get,
    /// Select the feed for the next manual update check.
    Set {
        #[arg(value_enum)]
        channel: UpdateChannel,
    },
}

#[derive(Clone, Copy, ValueEnum)]
pub(super) enum UpdateChannel {
    Release,
    Testing,
}

impl From<UpdateChannel> for preferences::UpdateChannel {
    fn from(value: UpdateChannel) -> Self {
        match value {
            UpdateChannel::Release => Self::Release,
            UpdateChannel::Testing => Self::Testing,
        }
    }
}

#[derive(Subcommand)]
pub(super) enum InputToggleCommand {
    /// Print ascii (Rime mode) or ime (TSF keyboard state).
    Get,
    /// Change the open/close behavior. Refocus the target application to apply.
    Set {
        #[arg(value_enum)]
        mode: InputToggle,
    },
}

#[derive(Clone, Copy, ValueEnum)]
pub(super) enum InputToggle {
    /// Keep TSF active and toggle Rime's ASCII mode (default).
    Ascii,
    /// Open or close the TSF keyboard itself.
    Ime,
}

impl From<InputToggle> for preferences::InputToggleMode {
    fn from(value: InputToggle) -> Self {
        match value {
            InputToggle::Ascii => Self::Ascii,
            InputToggle::Ime => Self::Ime,
        }
    }
}

#[derive(Subcommand)]
pub(super) enum DisplayLanguage {
    /// Print the saved language, or system for automatic selection.
    Get,
    /// Print the effective locale used by the configuration UI.
    Effective,
    /// Set a display language or follow the system.
    Set {
        #[arg(value_enum, ignore_case = true)]
        language: DisplayLocale,
    },
    /// Follow the Windows display language.
    Reset,
}

#[derive(Clone, Copy, ValueEnum)]
pub(super) enum DisplayLocale {
    System,
    #[value(name = "en-US", alias = "en")]
    English,
    #[value(name = "zh-Hans", alias = "chs")]
    SimplifiedChinese,
    #[value(name = "zh-Hant", alias = "cht")]
    TraditionalChinese,
    #[value(name = "ja-JP", alias = "ja")]
    Japanese,
    #[value(name = "ko-KR", alias = "ko")]
    Korean,
}

impl From<DisplayLocale> for Option<UiLanguage> {
    fn from(value: DisplayLocale) -> Self {
        match value {
            DisplayLocale::System => None,
            DisplayLocale::English => Some(UiLanguage::English),
            DisplayLocale::SimplifiedChinese => Some(UiLanguage::SimplifiedChinese),
            DisplayLocale::TraditionalChinese => Some(UiLanguage::TraditionalChinese),
            DisplayLocale::Japanese => Some(UiLanguage::Japanese),
            DisplayLocale::Korean => Some(UiLanguage::Korean),
        }
    }
}

impl UserDirectory {
    pub(super) fn execute(self, out: &mut impl Write) -> Result<()> {
        match self {
            UserDirectory::Get => writeln!(out, "{}", preferences::user_dir()?.display())?,
            UserDirectory::Set { path } => preferences::set_user_dir(&path)?,
            UserDirectory::Reset => preferences::reset_user_dir()?,
        }
        Ok(())
    }
}

impl DisplayLanguage {
    pub(super) fn execute(self, out: &mut impl Write) -> Result<()> {
        match self {
            DisplayLanguage::Get => writeln!(
                out,
                "{}",
                preferences::display_language()?.map_or("system", UiLanguage::locale_tag)
            )?,
            DisplayLanguage::Effective => writeln!(
                out,
                "{}",
                preferences::effective_display_language().locale_tag()
            )?,
            DisplayLanguage::Set { language } => {
                preferences::set_display_language(language.into())?
            }
            DisplayLanguage::Reset => preferences::set_display_language(None)?,
        }
        Ok(())
    }
}

impl UpdateCommand {
    pub(super) fn execute(self, out: &mut impl Write) -> Result<()> {
        match self {
            UpdateCommand::Status => writeln!(
                out,
                "{}",
                if preferences::automatic_update_checks()? {
                    "enabled"
                } else {
                    "disabled"
                }
            )?,
            UpdateCommand::Enable => preferences::set_automatic_update_checks(true)?,
            UpdateCommand::Disable => preferences::set_automatic_update_checks(false)?,
            UpdateCommand::Channel { command } => match command {
                UpdateChannelCommand::Get => {
                    writeln!(out, "{}", preferences::update_channel()?.name())?
                }
                UpdateChannelCommand::Set { channel } => {
                    preferences::set_update_channel(channel.into())?
                }
            },
        }
        Ok(())
    }
}

impl InputToggleCommand {
    pub(super) fn execute(self, out: &mut impl Write) -> Result<()> {
        match self {
            InputToggleCommand::Get => {
                writeln!(out, "{}", preferences::input_toggle_mode()?.name())?
            }
            InputToggleCommand::Set { mode } => preferences::set_input_toggle_mode(mode.into())?,
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Action, Cli};
    use clap::Parser;
    use std::path::Path;

    #[test]
    fn automatic_updates_cli_has_explicit_status_enable_and_disable_commands() {
        for verb in ["status", "enable", "disable"] {
            let cli = Cli::try_parse_from(["weasel-config", "update", verb]).unwrap();
            assert!(matches!(
                (verb, cli.command),
                (
                    "status",
                    Action::Update {
                        command: UpdateCommand::Status
                    }
                ) | (
                    "enable",
                    Action::Update {
                        command: UpdateCommand::Enable
                    }
                ) | (
                    "disable",
                    Action::Update {
                        command: UpdateCommand::Disable
                    }
                )
            ));
        }
        assert!(Cli::try_parse_from(["weasel-config", "update", "toggle"]).is_err());
    }

    #[test]
    fn update_channel_cli_accepts_only_the_two_upstream_feeds() {
        let cli = Cli::try_parse_from(["weasel-config", "update", "channel", "get"]).unwrap();
        assert!(matches!(
            cli.command,
            Action::Update {
                command: UpdateCommand::Channel {
                    command: UpdateChannelCommand::Get
                }
            }
        ));
        for (name, expected) in [
            ("release", preferences::UpdateChannel::Release),
            ("testing", preferences::UpdateChannel::Testing),
        ] {
            let cli =
                Cli::try_parse_from(["weasel-config", "update", "channel", "set", name]).unwrap();
            assert!(
                matches!(cli.command, Action::Update { command: UpdateCommand::Channel { command: UpdateChannelCommand::Set { channel } } }
                if preferences::UpdateChannel::from(channel) == expected)
            );
        }
        assert!(
            Cli::try_parse_from(["weasel-config", "update", "channel", "set", "beta"]).is_err()
        );
    }

    #[test]
    fn input_toggle_cli_accepts_only_the_two_upstream_modes() {
        let parsed = Cli::try_parse_from(["weasel-config", "input-toggle", "get"]).unwrap();
        assert!(matches!(
            parsed.command,
            Action::InputToggle {
                command: InputToggleCommand::Get
            }
        ));
        for (name, expected) in [
            ("ascii", preferences::InputToggleMode::Ascii),
            ("ime", preferences::InputToggleMode::Ime),
        ] {
            let parsed =
                Cli::try_parse_from(["weasel-config", "input-toggle", "set", name]).unwrap();
            assert!(
                matches!(parsed.command, Action::InputToggle { command: InputToggleCommand::Set { mode } }
                if preferences::InputToggleMode::from(mode) == expected)
            );
        }
        assert!(Cli::try_parse_from(["weasel-config", "input-toggle", "set", "auto"]).is_err());
    }

    #[test]
    fn user_preference_commands_parse_without_accessing_the_registry() {
        let args =
            Cli::try_parse_from(["weasel-config", "user-dir", "set", r"C:\Rime data"]).unwrap();
        assert!(
            matches!(args.command, Action::UserDir { command: UserDirectory::Set { path } }
            if path == Path::new(r"C:\Rime data"))
        );
        for (tag, expected) in [
            ("system", None),
            ("en-US", Some(UiLanguage::English)),
            ("zh-Hans", Some(UiLanguage::SimplifiedChinese)),
            ("zh-Hant", Some(UiLanguage::TraditionalChinese)),
            ("ja-JP", Some(UiLanguage::Japanese)),
            ("ko-KR", Some(UiLanguage::Korean)),
        ] {
            let args = Cli::try_parse_from(["weasel-config", "language", "set", tag]).unwrap();
            assert!(matches!(args.command, Action::Language {
                command: DisplayLanguage::Set { language }
            } if Option::<UiLanguage>::from(language) == expected));
        }
        assert!(Cli::try_parse_from(["weasel-config", "language", "set", "fr-FR"]).is_err());
    }
}
