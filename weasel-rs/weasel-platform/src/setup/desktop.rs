//! Identity of the actual desktop shell and its COM launch broker.
use super::{DesktopState, HResultError, terminated};
use crate::process::Sta;
use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::Path,
    ptr::null_mut,
};
use windows::{
    Win32::{
        Foundation::{E_ACCESSDENIED, E_FAIL, E_INVALIDARG},
        System::{
            Com::{CLSCTX_LOCAL_SERVER, CoCreateInstance, IDispatch, IServiceProvider},
            Variant::VARIANT,
        },
        UI::Shell::{
            IShellBrowser, IShellDispatch2, IShellFolderViewDual, IShellWindows,
            SID_STopLevelBrowser, SVGIO_BACKGROUND, SWC_DESKTOP, SWFO_NEEDDISPATCH, ShellWindows,
        },
    },
    core::{BSTR, Interface},
};
use windows_sys::Win32::{
    Foundation::HANDLE,
    Security::{
        EqualSid, GetTokenInformation, SECURITY_MAX_SID_SIZE, TOKEN_ELEVATION, TOKEN_QUERY,
        TOKEN_USER, TokenElevation, TokenUser,
    },
    System::Threading::{
        GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    },
    UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId, SW_SHOWNORMAL},
};

fn token(process: HANDLE) -> io::Result<OwnedHandle> {
    let mut handle = null_mut();
    // SAFETY: process is a live handle (or current-process pseudo-handle) and
    // the output storage is valid. TOKEN_QUERY requests read-only access.
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut handle) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the successful query supplies an owned token handle.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

fn shell_token() -> Result<OwnedHandle, DesktopState> {
    // SAFETY: GetShellWindow queries the current interactive desktop.
    let shell = unsafe { GetShellWindow() };
    if shell.is_null() {
        return Err(DesktopState::NoShell);
    }
    let mut pid = 0;
    // SAFETY: only reads the window's process ID; output is writable.
    unsafe { GetWindowThreadProcessId(shell, &mut pid) };
    if pid == 0 {
        return Err(DesktopState::QueryFailed);
    }
    // SAFETY: this opens the identified process with query-only access.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return Err(DesktopState::QueryFailed);
    }
    // SAFETY: a successful OpenProcess returns an owned kernel handle.
    let process = unsafe { OwnedHandle::from_raw_handle(process) };
    token(process.as_raw_handle()).map_err(|_| DesktopState::QueryFailed)
}

// The TOKEN_USER SID points into the same allocation; boxing keeps it stable
// until EqualSid returns. The maximum SID size bounds this fixed allocation.
#[repr(C)]
struct TokenUserBuffer {
    user: TOKEN_USER,
    sid: [u32; SECURITY_MAX_SID_SIZE as usize / size_of::<u32>()],
}

fn token_user(handle: &OwnedHandle) -> io::Result<Box<TokenUserBuffer>> {
    let mut data = Box::new(TokenUserBuffer {
        user: TOKEN_USER::default(),
        sid: [0; SECURITY_MAX_SID_SIZE as usize / size_of::<u32>()],
    });
    let mut length = 0;
    // SAFETY: stable aligned storage holds TOKEN_USER and the largest SID.
    if unsafe {
        GetTokenInformation(
            handle.as_raw_handle(),
            TokenUser,
            (&mut *data as *mut TokenUserBuffer).cast(),
            size_of::<TokenUserBuffer>() as u32,
            &mut length,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(data)
}

fn query(shell: &OwnedHandle) -> io::Result<DesktopState> {
    // SAFETY: the current process pseudo-handle is always valid.
    let current = token(unsafe { GetCurrentProcess() })?;
    let ours = token_user(&current)?;
    let theirs = token_user(shell)?;
    // SAFETY: both SIDs were supplied by GetTokenInformation and remain
    // backed by their boxed buffers during the comparison.
    if unsafe { EqualSid(ours.user.User.Sid, theirs.user.User.Sid) } == 0 {
        return Ok(DesktopState::DifferentUser);
    }
    let mut elevation = TOKEN_ELEVATION::default();
    let mut length = 0;
    // SAFETY: the token is live and the output struct is valid and sized.
    if unsafe {
        GetTokenInformation(
            shell.as_raw_handle(),
            TokenElevation,
            (&mut elevation as *mut TOKEN_ELEVATION).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut length,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(if elevation.TokenIsElevated == 0 {
        DesktopState::Ordinary
    } else {
        DesktopState::Elevated
    })
}

pub(super) fn state() -> DesktopState {
    match shell_token() {
        Ok(shell) => query(&shell).unwrap_or(DesktopState::QueryFailed),
        Err(state) => state,
    }
}

pub(super) fn start(root: &Path) -> Result<(), HResultError> {
    if !root.is_absolute() || terminated(root.as_os_str()).is_err() {
        return Err(HResultError(E_INVALIDARG.0));
    }
    let shell = shell_token().map_err(|_| HResultError(E_ACCESSDENIED.0))?;
    if query(&shell).ok() != Some(DesktopState::Ordinary) {
        return Err(HResultError(E_ACCESSDENIED.0));
    }
    let _apartment = Sta::new().map_err(HResultError)?;
    let launch = || -> windows::core::Result<()> {
        use std::os::windows::ffi::OsStrExt;
        let file = BSTR::from_wide(
            &root
                .join("WeaselServer.exe")
                .as_os_str()
                .encode_wide()
                .collect::<Vec<_>>(),
        );
        let directory = VARIANT::from(BSTR::from_wide(
            &root.as_os_str().encode_wide().collect::<Vec<_>>(),
        ));
        let show = VARIANT::from(SW_SHOWNORMAL);
        let empty = VARIANT::default();
        let mut hwnd = 0;
        // SAFETY: COM is initialized on this thread and all variant and output
        // parameters live through the calls. Typed interfaces release on Drop.
        unsafe {
            let windows: IShellWindows =
                CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
            let desktop =
                windows.FindWindowSW(&empty, &empty, SWC_DESKTOP, &mut hwnd, SWFO_NEEDDISPATCH)?;
            let provider: IServiceProvider = desktop.cast()?;
            let browser: IShellBrowser = provider.QueryService(&SID_STopLevelBrowser)?;
            let view = browser.QueryActiveShellView()?;
            let background: IDispatch = view.GetItemObject(SVGIO_BACKGROUND)?;
            let folder: IShellFolderViewDual = background.cast()?;
            let dispatch: IShellDispatch2 = folder.Application()?.cast()?;
            dispatch.ShellExecute(&file, &empty, &directory, &empty, &show)
        }
    };
    launch().map_err(|error| {
        let code = error.code().0;
        HResultError(if code < 0 { code } else { E_FAIL.0 })
    })
}
