//! Typed native startup and singleton ownership bridge.
use crate::{
    runtime::Runtime as ServerRuntime,
    startup::{
        Next,
        windows::{self, InstanceGuard},
    },
};
use std::panic::{AssertUnwindSafe, catch_unwind};
use windows_sys::Win32::Foundation::{ERROR_GEN_FAILURE, ERROR_INVALID_PARAMETER};

#[cxx::bridge]
mod bridge {
    #[repr(u32)]
    enum StartupNext {
        Exit,
        Run,
        RunWithUpdate,
        OpenUserDirectory,
        OpenInstallDirectory,
        Failed,
    }

    extern "Rust" {
        type ServerRuntime;
        type ServerInstance;
        fn create_server_runtime() -> Box<ServerRuntime>;
        /// Must run on the native window thread while all callbacks are alive.
        unsafe fn stop_server_runtime(runtime: &ServerRuntime) -> u32;
        fn server_startup(
            command_line: &[u16],
            ascii_enable: u32,
            ascii_disable: u32,
        ) -> StartupNext;
        fn acquire_server_instance() -> Box<ServerInstance>;
        fn current_server_pipe_name() -> Result<Vec<u16>>;
        fn error(self: &ServerInstance) -> u32;
    }
}

struct ServerInstance {
    _guard: Option<InstanceGuard>,
    error: u32,
}

impl ServerInstance {
    fn error(&self) -> u32 {
        self.error
    }
}

fn create_server_runtime() -> Box<ServerRuntime> {
    Box::new(ServerRuntime::default())
}

/// # Safety
/// Call on the window thread while the native context and callbacks remain
/// live; the call may pump sent messages and re-enter shared runtime access.
unsafe fn stop_server_runtime(runtime: &ServerRuntime) -> u32 {
    super::runtime::status(|| runtime.stop())
}

fn server_startup(
    command_line: &[u16],
    ascii_enable: u32,
    ascii_disable: u32,
) -> bridge::StartupNext {
    match catch_unwind(|| windows::run(command_line, ascii_enable, ascii_disable))
        .unwrap_or(Next::Failed)
    {
        Next::Exit => bridge::StartupNext::Exit,
        Next::Run => bridge::StartupNext::Run,
        Next::RunWithUpdate => bridge::StartupNext::RunWithUpdate,
        Next::OpenUserDirectory => bridge::StartupNext::OpenUserDirectory,
        Next::OpenInstallDirectory => bridge::StartupNext::OpenInstallDirectory,
        Next::Failed => bridge::StartupNext::Failed,
    }
}

fn acquire_server_instance() -> Box<ServerInstance> {
    let (guard, error) = match catch_unwind(AssertUnwindSafe(InstanceGuard::current_user)) {
        Ok(Ok(guard)) => (Some(guard), 0),
        Ok(Err(error)) => (
            None,
            error
                .raw_os_error()
                .map_or(ERROR_INVALID_PARAMETER, |code| code as u32),
        ),
        Err(_) => (None, ERROR_GEN_FAILURE),
    };
    Box::new(ServerInstance {
        _guard: guard,
        error,
    })
}

fn current_server_pipe_name() -> std::io::Result<Vec<u16>> {
    weasel_ipc::client::current_user_pipe_name()
}
