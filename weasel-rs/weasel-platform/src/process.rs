//! Process launch, session and shared native lifecycle primitives.
use std::io;

mod com;
mod mutex;
mod priority;
pub use com::Sta;
pub use mutex::NamedMutex;
#[cfg(feature = "logging")]
pub(crate) use priority::lower_current_log_writer;
pub(crate) use priority::priority_class_name;
pub use priority::{InputPriorityGuard, prioritize_current_input_thread};

/// Launch a bundled executable without inheriting handles or opening a console.
pub fn launch_sibling(root: &std::path::Path, filename: &str, args: &[&str]) -> io::Result<()> {
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
    let mut parts = std::path::Path::new(filename).components();
    if !root.is_absolute()
        || !matches!(parts.next(), Some(std::path::Component::Normal(_)))
        || parts.next().is_some()
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    std::process::Command::new(root.join(filename))
        .args(args)
        .current_dir(root)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()?;
    Ok(())
}

#[cfg(feature = "renderer-supervisor")]
mod renderer;
#[cfg(feature = "renderer-supervisor")]
pub use renderer::RendererProcess;

/// Terminal Services session of the current process, for session-local diagnostics.
pub fn session_id() -> io::Result<u32> {
    use windows_sys::Win32::System::{
        RemoteDesktop::ProcessIdToSessionId, Threading::GetCurrentProcessId,
    };
    let mut id = 0;
    // SAFETY: the output points to valid storage and the process ID is current.
    if unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut id) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(id)
}
