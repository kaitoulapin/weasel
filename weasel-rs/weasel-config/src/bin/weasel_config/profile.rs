//! Windows input profiles and legacy profile migration.

use std::io::{self, Write};

use clap::{Subcommand, ValueEnum};
use weasel_config::language_profile::{self, InputProfile, ProfileOperation};

use super::Result;

#[derive(Clone, Copy, ValueEnum)]
pub(super) enum ProfileLanguage {
    Hans,
    Hant,
    Hongkong,
    Macau,
    Singapore,
}

impl From<ProfileLanguage> for InputProfile {
    fn from(value: ProfileLanguage) -> Self {
        match value {
            ProfileLanguage::Hans => Self::Hans,
            ProfileLanguage::Hant => Self::Hant,
            ProfileLanguage::Hongkong => Self::Hongkong,
            ProfileLanguage::Macau => Self::Macau,
            ProfileLanguage::Singapore => Self::Singapore,
        }
    }
}

#[derive(Subcommand)]
pub(super) enum ProfileCommand {
    /// List configured Windows input methods and the default override.
    List,
    /// Enable Weasel TSF. An explicit --language may also add that language.
    Enable {
        #[arg(long, value_enum)]
        language: Option<ProfileLanguage>,
    },
    /// Disable Weasel TSF profiles for the current user.
    Disable {
        /// Allow Windows to remove a language whose last input method is Weasel.
        #[arg(long)]
        remove_language: bool,
    },
    /// Installer: enable a registered TSF profile and migrate legacy IMM settings.
    Install {
        #[arg(long, value_enum)]
        language: ProfileLanguage,
    },
    /// Installer: remove Weasel input profiles and legacy IMM registration.
    Uninstall {
        #[arg(long, value_enum)]
        language: ProfileLanguage,
    },
    /// Replace enabled legacy Weasel IMM profiles with TSF.
    Migrate {
        /// Print the migration plan without changing Windows settings.
        #[arg(long)]
        dry_run: bool,
    },
}

impl ProfileCommand {
    pub(super) fn execute(self) -> Result<i32> {
        let operation = match self {
            Self::Install { language } => {
                return Ok(language_profile::execute_setup(language.into(), false)?);
            }
            Self::Uninstall { language } => {
                return Ok(language_profile::execute_setup(language.into(), true)?);
            }
            Self::List => ProfileOperation::List,
            Self::Enable { language } => ProfileOperation::Enable(language.map(Into::into)),
            Self::Disable { remove_language } => ProfileOperation::Disable { remove_language },
            Self::Migrate { dry_run } => ProfileOperation::Migrate { dry_run },
        };
        io::stdout()
            .lock()
            .write_all(language_profile::execute(operation)?.as_bytes())?;
        Ok(0)
    }
}
