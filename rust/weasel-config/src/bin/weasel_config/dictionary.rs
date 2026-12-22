//! User dictionary commands.

use std::io::Write;
use std::path::Path;

use clap::Subcommand;
use weasel_config::Config;

use super::Result;

#[derive(Subcommand)]
pub(super) enum Dictionary {
    /// List user dictionary names.
    List,
    /// Write a native user dictionary snapshot.
    Backup { name: String },
    /// Restore a native user dictionary snapshot.
    Restore { file: String },
    /// Export a dictionary as text.
    Export { name: String, file: String },
    /// Import entries from a text file.
    Import { name: String, file: String },
}

impl Dictionary {
    pub(super) fn execute(self, config: Config, out: &mut impl Write) -> Result<()> {
        match self {
            Dictionary::List => {
                for name in config.dictionaries()? {
                    writeln!(out, "{name}")?;
                }
            }
            Dictionary::Backup { name } => writeln!(out, "{}", config.backup(&name)?.display())?,
            Dictionary::Restore { file } => config.restore(Path::new(&file))?,
            Dictionary::Export { name, file } => {
                writeln!(out, "{}", config.export(&name, Path::new(&file))?)?
            }
            Dictionary::Import { name, file } => {
                writeln!(out, "{}", config.import(&name, Path::new(&file))?)?
            }
        }
        Ok(())
    }
}
