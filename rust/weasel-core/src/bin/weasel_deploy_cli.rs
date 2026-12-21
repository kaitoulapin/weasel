#![windows_subsystem = "console"]
#![deny(unsafe_op_in_unsafe_fn)]

use std::ffi::OsString;
use std::io::{self, Write};
use std::process::Command;

use clap::{Parser, Subcommand};
use weasel_core::deploy_cli::{
    self, Exclusive, Maintenance, Profile, Transfer, pipe_name, version,
};
use windows_sys::Win32::System::Console::{CTRL_BREAK_EVENT, CTRL_C_EVENT, SetConsoleCtrlHandler};

#[derive(Parser)]
#[command(name = "weasel-deploy", version = version(), about = "Deploy and maintain a Weasel input method installation")]
struct Cli {
    #[command(subcommand)]
    command: Action,
}

#[derive(Subcommand)]
enum Action {
    /// Rebuild the installed Rime workspace and Weasel configuration.
    Deploy,
    /// Synchronize Rime user data and wait for the worker to finish.
    Sync,
    /// List, back up, restore, export or import user dictionaries.
    Dict {
        #[command(subcommand)]
        command: Dictionary,
    },
    /// Send maintenance requests to the running Weasel service.
    Maintenance {
        #[command(subcommand)]
        command: MaintenanceAction,
    },
}

#[derive(Subcommand)]
enum Dictionary {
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

#[derive(Subcommand)]
enum MaintenanceAction {
    /// Request maintenance and leave the service paused until 'leave'.
    Enter,
    /// Ask the service to resume normal operation.
    Leave,
    /// Run a program while holding the maintenance lock, then resume the service.
    Run {
        #[arg(last = true, required = true, value_name = "PROGRAM [ARGS...]")]
        program: Vec<OsString>,
    },
}

fn main() {
    // Help and invalid arguments finish here before any profile or IPC access.
    let code = match execute(Cli::parse().command) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("weasel-deploy: {error}");
            1
        }
    };
    // All maintenance guards were dropped inside execute; preserve Win32 exit codes.
    std::process::exit(code);
}

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn execute(action: Action) -> Result<i32> {
    let Some(_exclusive) = Exclusive::acquire()? else {
        return Err("another Weasel deployer is running".into());
    };
    let mut maintenance = Maintenance::acquire(pipe_name()?)?
        .ok_or("another Weasel maintenance operation is running")?;
    match action {
        Action::Maintenance {
            command: MaintenanceAction::Enter,
        } => {
            maintenance.enter_manual()?;
        }
        Action::Maintenance {
            command: MaintenanceAction::Leave,
        } => {
            maintenance.leave_manual()?;
        }
        Action::Maintenance {
            command: MaintenanceAction::Run { program },
        } => {
            return run_program(maintenance, &program);
        }
        operation => {
            let profile = Profile::installed()?;
            maintenance.enter(false)?;
            let result = run_operation(operation, &profile, &mut io::stdout().lock());
            let resumed = maintenance.finish();
            result?;
            resumed?;
        }
    }
    Ok(0)
}

fn run_operation(action: Action, profile: &Profile, out: &mut impl Write) -> Result<()> {
    let settings = profile.settings()?;
    match action {
        Action::Deploy => deploy_cli::deploy_workspace(&mut deploy_cli::open(settings)?)?,
        Action::Sync => {
            if !deploy_cli::sync_user_data(&mut deploy_cli::open(settings)?)? {
                return Err("librime did not start user data synchronization".into());
            }
        }
        Action::Dict { command } => match command {
            Dictionary::List => {
                for name in deploy_cli::user_dictionaries(settings)? {
                    writeln!(out, "{name}")?;
                }
            }
            Dictionary::Backup { name } => {
                let path = deploy_cli::backup_user_dictionary(settings, &name)?;
                writeln!(out, "{}", path.display())?;
            }
            command => {
                let transfer = match &command {
                    Dictionary::Restore { file } => Transfer::Restore(file),
                    Dictionary::Export { name, file } => Transfer::Export { name, file },
                    Dictionary::Import { name, file } => Transfer::Import { name, file },
                    _ => unreachable!("list and backup are handled above"),
                };
                if let Some(count) = deploy_cli::transfer(settings, transfer)? {
                    writeln!(out, "{count}")?;
                }
            }
        },
        Action::Maintenance { .. } => unreachable!("maintenance does not open a Rime profile"),
    }
    Ok(())
}

// Let the child receive Ctrl+C / Ctrl+Break as usual. Keep the parent alive
// long enough to wait for it and send the resume request.
unsafe extern "system" fn defer_console_interrupt(event: u32) -> i32 {
    i32::from(matches!(event, CTRL_C_EVENT | CTRL_BREAK_EVENT))
}

struct ConsoleInterruptGuard;

impl ConsoleInterruptGuard {
    fn register() -> io::Result<Self> {
        // SAFETY: this static Windows callback touches no shared state.
        if unsafe { SetConsoleCtrlHandler(Some(defer_console_interrupt), 1) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self)
    }
}

impl Drop for ConsoleInterruptGuard {
    fn drop(&mut self) {
        // SAFETY: remove the same static callback registered by this guard.
        unsafe { SetConsoleCtrlHandler(Some(defer_console_interrupt), 0) };
    }
}

fn run_program(mut maintenance: Maintenance, program: &[OsString]) -> Result<i32> {
    let (file, args) = program.split_first().ok_or("missing program")?;
    let _interrupt = ConsoleInterruptGuard::register()?;
    maintenance.enter(true)?;
    // No shell is inserted. The caller passes an executable and its argv.
    let child = Command::new(file).args(args).status();
    let resumed = maintenance.finish();
    if let Err(ref error) = resumed {
        eprintln!("weasel-deploy: could not send the resume request: {error}");
    }
    let code = child?.code().unwrap_or(1);
    Ok(if code == 0 && resumed.is_err() {
        1
    } else {
        code
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maintenance_run_keeps_child_arguments() {
        let cli = Cli::try_parse_from([
            "weasel-deploy",
            "maintenance",
            "run",
            "--",
            "test.exe",
            "--help",
            "with spaces",
        ])
        .unwrap();
        let Action::Maintenance {
            command: MaintenanceAction::Run { program },
        } = cli.command
        else {
            panic!("expected maintenance run");
        };
        assert_eq!(program, ["test.exe", "--help", "with spaces"]);
    }
    #[test]
    fn deploy_writes_only_to_an_isolated_rime_profile() {
        let root = tempfile::tempdir().unwrap();
        let shared = root.path().join("data");
        let user = root.path().join("user");
        let log = root.path().join("log");
        std::fs::create_dir(&shared).unwrap();
        std::fs::write(
            shared.join("default.yaml"),
            "config_version: '1.0'\nschema_list: []\n",
        )
        .unwrap();
        std::fs::write(
            shared.join("weasel.yaml"),
            "config_version: '1.0'\nstyle:\n  font_point: 23\n",
        )
        .unwrap();
        let profile = Profile::new(&shared, &user, &log, "Weasel test").unwrap();

        run_operation(Action::Deploy, &profile, &mut Vec::new()).unwrap();
        let built = std::fs::read_to_string(user.join("build").join("weasel.yaml")).unwrap();
        assert!(built.contains("font_point: 23"));
    }
}
