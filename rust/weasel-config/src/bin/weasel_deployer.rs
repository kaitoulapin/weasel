#![windows_subsystem = "console"]
#![deny(unsafe_op_in_unsafe_fn)]

#[cfg(all(windows, feature = "deployer-atl-probe"))]
fn main() -> std::process::ExitCode {
    use std::process::ExitCode;
    use weasel_config::deployer_entry::Sta;
    unsafe extern "C" {
        fn weasel_deployer_atl_probe() -> i32;
    }
    let Ok(_com) = Sta::new() else {
        return ExitCode::FAILURE;
    };
    // SAFETY: the isolated probe runs on this STA thread and does not retain data.
    ExitCode::from(u8::try_from(unsafe { weasel_deployer_atl_probe() }).unwrap_or(1))
}

#[cfg(all(windows, not(feature = "deployer-atl-probe")))]
fn main() -> std::process::ExitCode {
    use std::os::windows::ffi::OsStrExt;
    use std::process::ExitCode;
    use weasel_config::deployer_entry::{Action, Exclusive, Sta, parse_cli};

    unsafe extern "C" {
        fn weasel_deployer_detach_console();
        fn weasel_deployer_prepare_native() -> i32;
        fn weasel_deployer_init_atl() -> i32;
        fn weasel_deployer_term_atl();
        fn weasel_deployer_prepare_profile() -> i32;
        fn weasel_deployer_run_native(action: Action, argv: *const *const u16) -> i32;
    }

    // The guard is local to main. ATL must be torn down on the STA thread
    // before COM is uninitialized, including on early return.
    struct Atl(std::marker::PhantomData<std::rc::Rc<()>>);
    impl Atl {
        fn new() -> Option<Self> {
            // SAFETY: main has initialized STA and calls this only once.
            if unsafe { weasel_deployer_init_atl() } == 0 {
                return None;
            }
            Some(Self(std::marker::PhantomData))
        }
    }
    impl Drop for Atl {
        fn drop(&mut self) {
            // SAFETY: this guard exists only after successful initialization.
            unsafe { weasel_deployer_term_atl() };
        }
    }

    let args: Vec<Vec<u16>> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.encode_wide().chain([0]).collect())
        .collect();
    let argv: Vec<*const u16> = args.iter().map(|arg| arg.as_ptr()).collect();
    // SAFETY: each argument is NUL-terminated and all storage stays live
    // until the synchronous native call returns.
    let action = unsafe { parse_cli(argv.len(), argv.as_ptr()) };
    // Open Settings before initializing Rime or taking any maintenance lock.
    if matches!(action, Action::DictionaryDialog) {
        return match open_dictionary_settings() {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("Could not open Weasel Settings: {err}");
                ExitCode::FAILURE
            }
        };
    }
    if !matches!(
        action,
        Action::DictionaryHelp
            | Action::DictionaryUsageError
            | Action::DictionaryList
            | Action::DictionaryBackup
            | Action::DictionaryRestore
            | Action::DictionaryExport
            | Action::DictionaryImport
    ) {
        // SAFETY: runs once on the main thread, before dispatch.
        unsafe { weasel_deployer_detach_console() };
    }
    // SAFETY: the native process setup is called once, on the main thread.
    if unsafe { weasel_deployer_prepare_native() } == 0 {
        return ExitCode::FAILURE;
    }
    let Ok(_com) = Sta::new() else {
        return ExitCode::FAILURE;
    };
    let Some(_atl) = Atl::new() else {
        return ExitCode::FAILURE;
    };
    // SAFETY: ATL and COM are live; the native bridge does not retain data.
    if unsafe { weasel_deployer_prepare_profile() } == 0 {
        return ExitCode::FAILURE;
    }
    let Ok(Some(_exclusive)) = Exclusive::acquire() else {
        return ExitCode::FAILURE;
    };
    // SAFETY: action came from the validated argv; pointed-to UTF-16 storage,
    // the single-instance handle, ATL and COM stay alive through dispatch.
    let result = unsafe { weasel_deployer_run_native(action, argv.as_ptr()) };
    ExitCode::from(u8::try_from(result).unwrap_or(1))
}

#[cfg(all(windows, not(feature = "deployer-atl-probe")))]
fn open_dictionary_settings() -> std::io::Result<()> {
    use std::process::Command;

    let exe = std::env::current_exe()?;
    let dir = exe.parent().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "missing installation directory",
        )
    })?;
    Command::new(dir.join("weasel-config-ui.exe"))
        .current_dir(dir)
        .args(["--page", "dictionaries"])
        .spawn()?;
    Ok(())
}

#[cfg(not(windows))]
fn main() {
    compile_error!("WeaselDeployer is a Windows binary");
}
