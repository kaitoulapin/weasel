//! Remove only an authenticated regular file inside a release root.
//! The same open Windows handle is used to verify its bytes and mark it
//! for deletion, so a path replacement cannot redirect the deletion.
use std::{
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io,
    mem::size_of,
    os::windows::{
        ffi::OsStringExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Component, Path, PathBuf},
};
use windows_sys::Win32::Storage::FileSystem::{
    DELETE, FILE_ATTRIBUTE_REPARSE_POINT, FILE_DISPOSITION_INFO, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_READ, FILE_NAME_NORMALIZED, FILE_SHARE_READ,
    FileDispositionInfo, GetFinalPathNameByHandleW, SetFileInformationByHandle, VOLUME_NAME_DOS,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnedFileOutcome {
    Missing,
    Preserved,
    Removed,
}

fn handle_path(file: &File) -> io::Result<PathBuf> {
    let mut buffer = vec![0u16; 32768];
    // SAFETY: the owned File keeps the handle valid, and the writable UTF-16
    // buffer has exactly the capacity passed to Win32.
    let count = unsafe {
        GetFinalPathNameByHandleW(
            file.as_raw_handle(),
            buffer.as_mut_ptr(),
            buffer.len() as u32,
            FILE_NAME_NORMALIZED | VOLUME_NAME_DOS,
        )
    } as usize;
    if count == 0 {
        return Err(io::Error::last_os_error());
    }
    if count >= buffer.len() {
        return Err(io::Error::other(
            "owned resource path exceeds Windows bounds",
        ));
    }
    Ok(PathBuf::from(OsString::from_wide(&buffer[..count])))
}

fn same_path(left: &Path, right: &Path) -> bool {
    left.components().eq(right.components())
        || left
            .to_str()
            .zip(right.to_str())
            .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
}

fn checked_path(root: &Path, relative: &Path) -> io::Result<Result<PathBuf, OwnedFileOutcome>> {
    if relative.as_os_str().is_empty()
        || !relative
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "unsafe bundle relative path",
        ));
    }
    let root = root.canonicalize()?;
    let mut path = root.clone();
    for component in relative.components() {
        path.push(component);
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 => {
                return Ok(Err(OwnedFileOutcome::Preserved));
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(Err(OwnedFileOutcome::Missing));
            }
            Err(error) => return Err(error),
        }
    }
    Ok(Ok(path))
}

/// Verify and delete the exact opened regular file, never following a
/// reparse point or deleting a path outside the canonical release root.
/// The caller supplies an ownership predicate (e.g. SHA256 membership).
pub fn remove_owned_file(
    root: &Path,
    relative: &Path,
    verify: impl FnOnce(&mut File) -> io::Result<bool>,
) -> io::Result<OwnedFileOutcome> {
    let path = match checked_path(root, relative)? {
        Ok(path) => path,
        Err(outcome) => return Ok(outcome),
    };
    if !path.is_file() {
        return Ok(OwnedFileOutcome::Preserved);
    }
    let mut file = match OpenOptions::new()
        .read(true)
        .access_mode(FILE_GENERIC_READ | DELETE)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(&path)
    {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(OwnedFileOutcome::Missing);
        }
        Err(error) => return Err(error),
    };
    let metadata = file.metadata()?;
    if !metadata.is_file()
        || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || !same_path(&handle_path(&file)?, &path)
        || !verify(&mut file)?
    {
        return Ok(OwnedFileOutcome::Preserved);
    }
    let disposition = FILE_DISPOSITION_INFO { DeleteFile: 1 };
    // SAFETY: the verified, open regular-file handle has DELETE access. The
    // input is the exact fixed-size FILE_DISPOSITION_INFO structure. The
    // restrictive sharing mode prevents writes or replacement during hashing.
    if unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfo,
            (&disposition as *const FILE_DISPOSITION_INFO).cast(),
            size_of::<FILE_DISPOSITION_INFO>() as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    drop(file);
    Ok(OwnedFileOutcome::Removed)
}

/// Remove only an empty directory derived from an obsolete manifest path.
/// Win32 refuses this disposition if any file or subdirectory remains.
pub fn remove_empty_owned_directory(root: &Path, relative: &Path) -> io::Result<OwnedFileOutcome> {
    let path = match checked_path(root, relative)? {
        Ok(path) => path,
        Err(outcome) => return Ok(outcome),
    };
    if !path.is_dir() || fs::read_dir(&path)?.next().is_some() {
        return Ok(OwnedFileOutcome::Preserved);
    }
    let directory = OpenOptions::new()
        .read(true)
        .access_mode(FILE_GENERIC_READ | DELETE)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(&path)?;
    let metadata = directory.metadata()?;
    if !metadata.is_dir()
        || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || !same_path(&handle_path(&directory)?, &path)
    {
        return Ok(OwnedFileOutcome::Preserved);
    }
    let disposition = FILE_DISPOSITION_INFO { DeleteFile: 1 };
    // SAFETY: the checked directory handle is live, targets the exact path
    // and has DELETE access. A nonempty directory cannot be removed this way.
    if unsafe {
        SetFileInformationByHandle(
            directory.as_raw_handle(),
            FileDispositionInfo,
            (&disposition as *const FILE_DISPOSITION_INFO).cast(),
            size_of::<FILE_DISPOSITION_INFO>() as u32,
        )
    } == 0
    {
        return Ok(OwnedFileOutcome::Preserved);
    }
    drop(directory);
    Ok(OwnedFileOutcome::Removed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    #[test]
    fn authenticates_before_deleting_and_rejects_escape() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("resource");
        fs::write(&file, b"packaged").unwrap();
        assert_eq!(
            remove_owned_file(root.path(), Path::new("resource"), |_| Ok(false)).unwrap(),
            OwnedFileOutcome::Preserved
        );
        assert_eq!(fs::read(&file).unwrap(), b"packaged");
        assert!(remove_owned_file(root.path(), Path::new("../other"), |_| Ok(true)).is_err());
        let removed = remove_owned_file(root.path(), Path::new("resource"), |file| {
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes)?;
            Ok(bytes == b"packaged")
        })
        .unwrap();
        assert_eq!(removed, OwnedFileOutcome::Removed);
        assert!(!file.exists());
        assert_eq!(
            remove_owned_file(root.path(), Path::new("resource"), |_| Ok(true)).unwrap(),
            OwnedFileOutcome::Missing
        );
    }

    #[test]
    fn removes_only_empty_directories() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("empty")).unwrap();
        fs::create_dir(root.path().join("occupied")).unwrap();
        fs::write(root.path().join("occupied/preserve"), b"keep").unwrap();
        assert_eq!(
            remove_empty_owned_directory(root.path(), Path::new("empty")).unwrap(),
            OwnedFileOutcome::Removed
        );
        assert!(!root.path().join("empty").exists());
        assert_eq!(
            remove_empty_owned_directory(root.path(), Path::new("occupied")).unwrap(),
            OwnedFileOutcome::Preserved
        );
        assert!(root.path().join("occupied/preserve").exists());
    }

    #[test]
    fn junction_or_symlink_is_not_followed() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("keep"), b"unchanged").unwrap();
        let link = root.path().join("link");
        // Developer Mode or administrator rights may be required for symlinks.
        if std::os::windows::fs::symlink_dir(outside.path(), &link).is_err() {
            return;
        }
        assert_eq!(
            remove_owned_file(root.path(), Path::new("link/keep"), |_| Ok(true)).unwrap(),
            OwnedFileOutcome::Preserved
        );
        assert_eq!(fs::read(outside.path().join("keep")).unwrap(), b"unchanged");
    }
}
