#![windows_subsystem = "console"]
#![forbid(unsafe_code)]

mod bundle;
mod dictionary;
#[cfg(feature = "vello-settings")]
mod experimental;
mod folders;
mod maintenance;
mod output;
mod portable;
mod preferences;
mod profile;
mod scheme;
mod setup;
mod style;
mod theme;

use std::io::{self, IsTerminal};

use clap::{Parser, Subcommand};
use weasel_config::{Config, maintenance_cli::version};

use dictionary::Dictionary;
#[cfg(feature = "vello-settings")]
use experimental::Experimental;
use folders::FolderCommand;
use maintenance::MaintenanceAction;
use output::ListFormat;
use preferences::{DisplayLanguage, InputToggleCommand, UpdateCommand, UserDirectory};
use profile::ProfileCommand;
use scheme::Schemes;
use setup::SetupCommand;
use style::Style;
use theme::Theme;

#[derive(Parser)]
#[command(name = "weasel-config", version = version(), about = "Configure, deploy and maintain Weasel")]
struct Cli {
    #[command(subcommand)]
    command: Action,
}

#[derive(Subcommand)]
enum Action {
    /// Rebuild the installed Rime workspace and Weasel configuration.
    Deploy,
    /// Recompile and refresh only frontend configuration, without engine maintenance.
    ReloadFrontend,
    /// Synchronize Rime user data and wait for the worker to finish.
    Sync,
    /// List, back up, restore, export or import user dictionaries.
    Dict {
        #[command(subcommand)]
        command: Dictionary,
    },
    /// Control which input schemes appear in the switcher.
    Schema {
        #[command(subcommand)]
        command: Schemes,
    },
    /// Inspect or configure candidate-panel color presets.
    Theme {
        #[command(subcommand)]
        command: Theme,
    },
    /// Inspect or change the global candidate-window style.
    Style {
        #[command(subcommand)]
        command: Style,
    },
    /// Inspect or change an input behavior.
    Behavior {
        #[command(subcommand)]
        command: BehaviorCommand,
    },
    /// Inspect or configure Rabbit-only experimental features.
    #[cfg(feature = "vello-settings")]
    Experimental {
        #[command(subcommand)]
        command: Experimental,
    },
    /// Resolve or open Weasel's user, program and log directories.
    Folder {
        #[command(subcommand)]
        command: FolderCommand,
    },
    /// Inspect or change the current user's Rime data directory.
    UserDir {
        #[command(subcommand)]
        command: UserDirectory,
    },
    /// Inspect or change Weasel's display language.
    Language {
        #[command(subcommand)]
        command: DisplayLanguage,
    },
    /// Configure automatic update checks for the current user.
    Update {
        #[command(subcommand)]
        command: UpdateCommand,
    },
    /// Configure the TSF keyboard open/close behavior (usually Ctrl+Space).
    InputToggle {
        #[command(subcommand)]
        command: InputToggleCommand,
    },
    /// Inspect or manage Windows input profiles for the current user.
    Profile {
        #[command(subcommand)]
        command: ProfileCommand,
    },
    /// Register or unregister the system-wide Weasel text service (administrator).
    Setup {
        #[arg(long, hide = true)]
        elevated: bool,
        #[arg(long, hide = true)]
        portable_context: bool,
        #[command(subcommand)]
        command: SetupCommand,
    },
    /// Send maintenance requests to the running Weasel service.
    Maintenance {
        #[command(subcommand)]
        command: MaintenanceAction,
    },
}

#[derive(Subcommand)]
enum BehaviorCommand {
    /// Display input behaviors and Rabbit availability.
    Get,
    /// Keep or discard text when the host externally terminates an inline composition.
    DiscardExternalPreedit {
        #[arg(value_enum)]
        value: BehaviorSwitch,
    },
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum BehaviorSwitch {
    On,
    Off,
}

fn main() {
    // Help and invalid arguments finish here before any profile or IPC access.
    let code = match execute(Cli::parse().command) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("weasel-config: {error}");
            1
        }
    };
    // All maintenance guards were dropped inside execute; preserve Win32 exit codes.
    std::process::exit(code);
}

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

fn execute(action: Action) -> Result<i32> {
    // These commands own their process/IPC lifecycle and may return native
    // exit codes. Keep them outside the ordinary stdout formatting path.
    let action = match action {
        Action::Setup {
            command,
            elevated,
            portable_context,
        } => return command.execute(elevated, portable_context),
        Action::Profile { command } => return command.execute(),
        Action::Maintenance { command } => return command.execute(),
        action => action,
    };

    let stdout = io::stdout();
    let format = if stdout.is_terminal() {
        ListFormat::Columns
    } else {
        ListFormat::Tsv
    };
    let mut out = stdout.lock();
    let config = Config;
    match action {
        Action::Deploy => config.deploy()?,
        Action::ReloadFrontend => config.reload_frontend()?,
        Action::Sync => config.sync()?,
        Action::Dict { command } => command.execute(config, &mut out)?,
        Action::Schema { command } => command.execute(config, &mut out, format)?,
        Action::Theme { command } => command.execute(config, &mut out, format)?,
        Action::Style { command } => command.execute(config, &mut out, format)?,
        Action::Behavior { command } => match command {
            BehaviorCommand::Get => {
                use std::io::Write;
                let value = config.input_behavior()?;
                writeln!(out, "global_ascii={}", value.global_ascii)?;
                writeln!(out, "global_schema={}", value.global_schema)?;
                writeln!(
                    out,
                    "discard_preedit_on_external_termination={}",
                    value.discard_preedit_on_external_termination
                )?;
                writeln!(out, "rabbit_available={}", value.rabbit_available)?;
            }
            BehaviorCommand::DiscardExternalPreedit { value } => {
                config.set_input_behavior(
                    weasel_config::BehaviorOption::DiscardExternalPreedit,
                    matches!(value, BehaviorSwitch::On),
                )?;
            }
        },
        #[cfg(feature = "vello-settings")]
        Action::Experimental { command } => command.execute(config, &mut out)?,
        Action::Folder { command } => command.execute(config, &mut out)?,
        Action::UserDir { command } => command.execute(&mut out)?,
        Action::Language { command } => command.execute(&mut out)?,
        Action::Update { command } => command.execute(&mut out)?,
        Action::InputToggle { command } => command.execute(&mut out)?,
        Action::Setup { .. } | Action::Profile { .. } | Action::Maintenance { .. } => {
            unreachable!("lifecycle commands are dispatched above")
        }
    }
    Ok(0)
}

#[cfg(test)]
#[test]
fn experimental_command_matches_build_features() {
    use clap::CommandFactory;
    let help = Cli::command().render_long_help().to_string();
    assert_eq!(
        help.contains("experimental"),
        cfg!(feature = "vello-settings")
    );
    assert_eq!(
        Cli::try_parse_from(["weasel-config", "experimental", "render-backend", "get"]).is_ok(),
        cfg!(feature = "vello-settings")
    );
}
