#![windows_subsystem = "console"]
#![deny(unsafe_op_in_unsafe_fn)]

use std::ffi::OsString;
use std::io::{self, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::process::Command;
use std::ptr::null;
use std::sync::atomic::{AtomicBool, Ordering};

use clap::{Parser, Subcommand};
use weasel_deployer::deploy_cli::{
    self, Exclusive, Maintenance, Profile, Transfer, pipe_name, version,
};
use windows_sys::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, GetLastError, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::System::Console::{CTRL_BREAK_EVENT, CTRL_C_EVENT, SetConsoleCtrlHandler};
use windows_sys::Win32::System::Threading::{
    CreateEventW, EVENT_MODIFY_STATE, OpenEventW, SetEvent, WaitForSingleObject,
};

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
    // The foreground "enter" already holds the exclusive lock. "leave" signals
    // that owner, rather than racing a second maintenance transaction.
    if matches!(
        action,
        Action::Maintenance {
            command: MaintenanceAction::Leave
        }
    ) && ManualStop::signal(MANUAL_STOP)?
    {
        println!("Requested the foreground maintenance session to resume Weasel.");
        return Ok(0);
    }
    let Some(_exclusive) = Exclusive::acquire()? else {
        return Err("another Weasel deployer is running".into());
    };
    let mut maintenance = Maintenance::acquire(pipe_name()?)?
        .ok_or("another Weasel maintenance operation is running")?;
    match action {
        Action::Maintenance {
            command: MaintenanceAction::Enter,
        } => {
            hold_maintenance(maintenance)?;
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

const MANUAL_STOP: &str = r"Local\WeaselDeployerManualMaintenanceStop";
static INTERRUPTED: AtomicBool = AtomicBool::new(false);

struct ManualStop(OwnedHandle);

impl ManualStop {
    fn create(name: &str) -> io::Result<Self> {
        let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
        // SAFETY: the name is NUL-terminated. Use default security and a
        // non-inheritable handle so the stop event stays local to the owner.
        let raw = unsafe { CreateEventW(null(), 1, 0, name.as_ptr()) };
        // SAFETY: inspect the status before any call can overwrite it.
        let error = unsafe { GetLastError() };
        if raw.is_null() {
            return Err(io::Error::from_raw_os_error(error as i32));
        }
        // SAFETY: CreateEventW returned an owned handle.
        let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
        if error == ERROR_ALREADY_EXISTS {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "a foreground maintenance session is already registered",
            ));
        }
        Ok(Self(handle))
    }

    fn signal(name: &str) -> io::Result<bool> {
        let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
        // SAFETY: the name is NUL-terminated for the duration of OpenEventW.
        let raw = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr()) };
        if raw.is_null() {
            let error = io::Error::last_os_error();
            return if error.kind() == io::ErrorKind::NotFound {
                Ok(false)
            } else {
                Err(error)
            };
        }
        // SAFETY: OpenEventW returned an owned handle with permission to signal.
        let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
        // SAFETY: the owned event stays live through SetEvent.
        if unsafe { SetEvent(handle.as_raw_handle()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(true)
    }

    fn wait(&self, interrupted: &AtomicBool) -> io::Result<()> {
        while !interrupted.load(Ordering::Relaxed) {
            // SAFETY: self owns the live event. The short wait lets the main
            // thread notice Ctrl+C without sharing handles with the callback.
            match unsafe { WaitForSingleObject(self.0.as_raw_handle(), 100) } {
                WAIT_OBJECT_0 => break,
                WAIT_TIMEOUT => continue,
                _ => return Err(io::Error::last_os_error()),
            }
        }
        Ok(())
    }
}

fn hold_maintenance(mut maintenance: Maintenance) -> Result<()> {
    let _interrupt = ConsoleInterruptGuard::register()?;
    let stop = ManualStop::create(MANUAL_STOP)?;
    maintenance.enter(true)?;
    println!(
        "Maintenance active. Keep this terminal open. Press Ctrl+C or use 'maintenance leave' in another terminal."
    );
    stop.wait(&INTERRUPTED)?;
    // Release the mutex before the existing server initializes Rime.
    maintenance.finish()?;
    println!("Sent the resume request to Weasel.");
    Ok(())
}

// Let a child still receive Ctrl+C / Ctrl+Break. The parent stays alive
// until it can release the mutex and ask Weasel to resume.
unsafe extern "system" fn defer_console_interrupt(event: u32) -> i32 {
    if matches!(event, CTRL_C_EVENT | CTRL_BREAK_EVENT) {
        INTERRUPTED.store(true, Ordering::Relaxed);
        1
    } else {
        0
    }
}

struct ConsoleInterruptGuard;

impl ConsoleInterruptGuard {
    fn register() -> io::Result<Self> {
        INTERRUPTED.store(false, Ordering::Relaxed);
        // SAFETY: the static callback only updates an atomic flag.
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
    fn leave_signals_only_the_foreground_event() {
        let name = format!(r"Local\WeaselManualStopFixture-{}", std::process::id());
        assert!(!ManualStop::signal(&name).unwrap());
        let event = ManualStop::create(&name).unwrap();
        assert!(ManualStop::create(&name).is_err());
        assert!(ManualStop::signal(&name).unwrap());
        event.wait(&AtomicBool::new(false)).unwrap();
        drop(event);
        assert!(!ManualStop::signal(&name).unwrap());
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
