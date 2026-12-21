#![windows_subsystem = "console"]
#![deny(unsafe_op_in_unsafe_fn)]

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    use std::os::windows::ffi::OsStrExt;
    use std::process::ExitCode;
    use weasel_core::deployer_entry::{Action, parse_cli};

    unsafe extern "C" {
        fn weasel_deployer_detach_console();
        fn weasel_deployer_run_native(action: Action, argv: *const *const u16) -> i32;
    }

    let args: Vec<Vec<u16>> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.encode_wide().chain([0]).collect())
        .collect();
    let argv: Vec<*const u16> = args.iter().map(|arg| arg.as_ptr()).collect();
    // SAFETY: each argument is NUL-terminated and all storage stays live
    // until the synchronous native call returns.
    let result = unsafe {
        let action = parse_cli(argv.len(), argv.as_ptr());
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
            weasel_deployer_detach_console();
        }
        weasel_deployer_run_native(action, argv.as_ptr())
    };
    ExitCode::from(u8::try_from(result).unwrap_or(1))
}

#[cfg(not(windows))]
fn main() {
    compile_error!("WeaselDeployer is a Windows binary");
}
