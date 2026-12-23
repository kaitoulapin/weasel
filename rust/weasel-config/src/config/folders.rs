use std::{
    fs, io,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
};

use windows_sys::Win32::UI::{
    Shell::{SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW},
    WindowsAndMessaging::SW_SHOWNORMAL,
};
use windows_sys::w;

use crate::deployer::{
    process::Sta,
    profile::{log_dir, program_dir, user_dir},
};

/// The same three directories exposed by Weasel's native tray menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Folder {
    User,
    Program,
    Log,
}

impl Folder {
    /// Resolves the actual path, including the user's custom RimeUserDir.
    pub fn path(self) -> io::Result<PathBuf> {
        match self {
            Self::User => user_dir(),
            Self::Program => program_dir(),
            Self::Log => log_dir(),
        }
    }

    pub(super) fn open(self) -> io::Result<()> {
        let path = self.path()?;
        prepare_directory(&path, self != Self::Program)?;
        open_directory(&path)
    }
}

fn prepare_directory(path: &Path, create: bool) -> io::Result<()> {
    if create {
        fs::create_dir_all(path)?;
    }
    if !fs::metadata(path)?.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotADirectory,
            "Not a directory",
        ));
    }
    Ok(())
}

#[allow(unsafe_code, reason = "ShellExecuteExW adapter")]
fn open_directory(path: &Path) -> io::Result<()> {
    // Shell extensions may require STA. Balance the initialization even on error.
    let _sta = Sta::new()
        .map_err(|status| io::Error::other(format!("Could not initialize COM: 0x{status:08X}")))?;
    let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut info = SHELLEXECUTEINFOW {
        cbSize: u32::try_from(std::mem::size_of::<SHELLEXECUTEINFOW>())
            .expect("Shell structure fits DWORD"),
        fMask: SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC,
        lpVerb: w!("explore"),
        lpFile: path.as_ptr(),
        nShow: SW_SHOWNORMAL,
        ..Default::default()
    };
    // SAFETY: the structure is initialized and its UTF-16 inputs remain live.
    // No process handle is requested; the shell owns the Explorer window.
    if unsafe { ShellExecuteExW(&mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_use_the_same_paths_as_the_profile() {
        assert_eq!(Folder::User.path().unwrap(), user_dir().unwrap());
        assert_eq!(Folder::Program.path().unwrap(), program_dir().unwrap());
        assert_eq!(Folder::Log.path().unwrap(), log_dir().unwrap());
    }

    #[test]
    fn creates_missing_user_and_log_folders_but_not_program_folders() {
        let temp = tempfile::tempdir().unwrap();
        let missing = temp.path().join("中文 folder").join("nested");
        assert_eq!(
            prepare_directory(&missing, false).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        assert!(!missing.exists());
        prepare_directory(&missing, true).unwrap();
        assert!(missing.is_dir());
        prepare_directory(&missing, false).unwrap();

        let file = temp.path().join("file");
        fs::write(&file, b"test").unwrap();
        assert_eq!(
            prepare_directory(&file, false).unwrap_err().kind(),
            io::ErrorKind::NotADirectory
        );
        assert!(prepare_directory(&file, true).is_err());
    }
}
