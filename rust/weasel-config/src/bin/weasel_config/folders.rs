//! Resolve and open the shared Weasel directories.

use std::io::Write;

use clap::{Subcommand, ValueEnum};
use weasel_config::{Config, Folder};

use super::Result;

#[derive(Subcommand)]
pub(super) enum FolderCommand {
    /// Print the resolved directory path without opening or creating it.
    Path { folder: FolderName },
    /// Open the directory in File Explorer.
    Open { folder: FolderName },
}

#[derive(Clone, Copy, ValueEnum)]
pub(super) enum FolderName {
    User,
    Program,
    Log,
}

impl From<FolderName> for Folder {
    fn from(folder: FolderName) -> Self {
        match folder {
            FolderName::User => Self::User,
            FolderName::Program => Self::Program,
            FolderName::Log => Self::Log,
        }
    }
}

impl FolderCommand {
    pub(super) fn execute(self, config: Config, out: &mut impl Write) -> Result<()> {
        match self {
            FolderCommand::Path { folder } => {
                writeln!(out, "{}", Folder::from(folder).path()?.display())?;
            }
            FolderCommand::Open { folder } => config.open_folder(folder.into())?,
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Action, Cli};
    use clap::Parser;

    #[test]
    fn folder_commands_use_the_three_shared_folder_kinds() {
        for (name, expected) in [
            ("user", Folder::User),
            ("program", Folder::Program),
            ("log", Folder::Log),
        ] {
            for action in ["path", "open"] {
                let cli = Cli::try_parse_from(["weasel-config", "folder", action, name]).unwrap();
                match cli.command {
                    Action::Folder {
                        command: FolderCommand::Path { folder },
                    } if action == "path" => assert_eq!(Folder::from(folder), expected),
                    Action::Folder {
                        command: FolderCommand::Open { folder },
                    } if action == "open" => assert_eq!(Folder::from(folder), expected),
                    _ => panic!("unexpected folder command"),
                }
            }
        }
        assert!(Cli::try_parse_from(["weasel-config", "folder", "path", "other"]).is_err());
        assert!(Cli::try_parse_from(["weasel-config", "folder", "open", "user", "log"]).is_err());
        let mut output = Vec::new();
        let action = Cli::try_parse_from(["weasel-config", "folder", "path", "program"])
            .unwrap()
            .command;
        let Action::Folder { command } = action else {
            panic!("expected folder command");
        };
        command.execute(Config, &mut output).unwrap();
        assert_eq!(
            String::from_utf8(output).unwrap(),
            format!("{}\n", Folder::Program.path().unwrap().display())
        );
    }
}
