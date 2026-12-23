//! Foreground maintenance sessions, stop events and child-process handling.

use clap::Subcommand;
use std::ffi::OsString;
use std::process::Command;
use weasel_config::maintenance_cli::{Exclusive, Maintenance, pipe_name};
use weasel_platform::console::{ConsoleInterruptGuard, NamedEvent};

use super::Result;

#[derive(Subcommand)]
pub(super) enum MaintenanceAction {
    /// Hold maintenance in this terminal until Ctrl+C or 'leave'.
    Enter,
    /// Ask the service to resume normal operation.
    Leave,
    /// Run a program while holding the maintenance lock, then resume the service.
    Run {
        #[arg(last = true, required = true, value_name = "PROGRAM [ARGS...]")]
        program: Vec<OsString>,
    },
}

impl MaintenanceAction {
    pub(super) fn execute(self) -> Result<i32> {
        // The foreground "enter" already holds the exclusive lock. "leave" signals
        // that owner, rather than racing a second maintenance transaction.
        if matches!(self, Self::Leave) && NamedEvent::signal(MANUAL_STOP)? {
            println!("Requested the foreground maintenance session to resume Weasel.");
            return Ok(0);
        }
        let Some(_exclusive) = Exclusive::acquire()? else {
            return Err("another Weasel deployer is running".into());
        };
        let maintenance = Maintenance::acquire(pipe_name()?)?
            .ok_or("another Weasel maintenance operation is running")?;
        match self {
            Self::Enter => hold_maintenance(maintenance)?,
            Self::Leave => maintenance.leave_manual()?,
            Self::Run { program } => return run_program(maintenance, &program),
        }
        Ok(0)
    }
}

const MANUAL_STOP: &str = r"Local\WeaselDeployerManualMaintenanceStop";

fn hold_maintenance(mut maintenance: Maintenance) -> Result<()> {
    let interrupt = ConsoleInterruptGuard::register()?;
    let stop = NamedEvent::create(MANUAL_STOP)?;
    maintenance.enter(true)?;
    println!(
        "Maintenance active. Keep this terminal open. Press Ctrl+C or use 'maintenance leave' in another terminal."
    );
    stop.wait(|| interrupt.interrupted())?;
    // Release the mutex before the existing server initializes Rime.
    maintenance.finish()?;
    println!("Sent the resume request to Weasel.");
    Ok(())
}

fn run_program(mut maintenance: Maintenance, program: &[OsString]) -> Result<i32> {
    let (file, args) = program.split_first().ok_or("missing program")?;
    let _interrupt = ConsoleInterruptGuard::register()?;
    maintenance.enter(true)?;
    // No shell is inserted. The caller passes an executable and its argv.
    let child = Command::new(file).args(args).status();
    let resumed = maintenance.finish();
    if let Err(ref error) = resumed {
        eprintln!("weasel-config: could not send the resume request: {error}");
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
    use crate::{Action, Cli};
    use clap::Parser;

    #[test]
    fn maintenance_run_keeps_child_arguments() {
        let cli = Cli::try_parse_from([
            "weasel-config",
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
    fn leave_signals_only_the_foreground_event() {
        let name = format!(r"Local\WeaselManualStopFixture-{}", std::process::id());
        assert!(!NamedEvent::signal(&name).unwrap());
        let event = NamedEvent::create(&name).unwrap();
        assert!(NamedEvent::create(&name).is_err());
        assert!(NamedEvent::signal(&name).unwrap());
        event.wait(|| false).unwrap();
        drop(event);
        assert!(!NamedEvent::signal(&name).unwrap());
    }
}
