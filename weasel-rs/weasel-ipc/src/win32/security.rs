use std::io;
use std::mem::size_of;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows_sys::w;

// Keep the previous native security policy exactly: low-integrity mandatory
// label, full file access to SYSTEM, Everyone and All Application Packages.
// Protected-mode and UWP clients rely on it; don't broaden privileges here.
const WEASEL_SDDL: windows_sys::core::PCWSTR =
    w!("S:(ML;;NW;;;LW)D:(A;;FA;;;SY)(A;;FA;;;WD)(A;;FA;;;AC)");

struct Descriptor(PSECURITY_DESCRIPTOR);

impl Drop for Descriptor {
    fn drop(&mut self) {
        // SAFETY: ConvertStringSecurityDescriptorToSecurityDescriptorW
        // allocated this descriptor with LocalAlloc.
        unsafe { LocalFree(self.0) };
    }
}

pub(crate) struct PipeSecurity {
    attributes: Option<SECURITY_ATTRIBUTES>,
    _descriptor: Option<Descriptor>,
}

impl PipeSecurity {
    pub(crate) fn new(weasel: bool) -> io::Result<Self> {
        if !weasel {
            return Ok(Self {
                attributes: None,
                _descriptor: None,
            });
        }
        let mut raw = null_mut();
        // SAFETY: static terminated SDDL and writable out pointer; on
        // success the caller owns the returned descriptor.
        if unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                WEASEL_SDDL,
                SDDL_REVISION_1,
                &mut raw,
                null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        let descriptor = Descriptor(raw);
        Ok(Self {
            attributes: Some(SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor.0,
                // Child processes (Settings, renderer, etc.) must never keep a
                // server endpoint alive after the service shuts down.
                bInheritHandle: 0,
            }),
            _descriptor: Some(descriptor),
        })
    }

    pub(super) fn as_ptr(&self) -> *const SECURITY_ATTRIBUTES {
        self.attributes.as_ref().map_or(null(), std::ptr::from_ref)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_pipe_does_not_outlive_parent_when_child_is_running() {
        use std::{
            os::windows::{
                io::{FromRawHandle, OwnedHandle},
                process::CommandExt,
            },
            process::Command,
            time::Duration,
        };
        use windows_sys::Win32::{
            Foundation::{ERROR_FILE_NOT_FOUND, GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE},
            Storage::FileSystem::{CreateFileW, OPEN_EXISTING, PIPE_ACCESS_DUPLEX},
            System::{
                Pipes::{CreateNamedPipeW, PIPE_TYPE_MESSAGE},
                Threading::CREATE_NO_WINDOW,
            },
        };
        const FIXTURE: &str = "WEASEL_PIPE_INHERITANCE_CHILD";
        if std::env::var_os(FIXTURE).is_some() {
            std::thread::sleep(Duration::from_secs(2));
            return;
        }
        let name = format!(r"\\.\pipe\WeaselPipeInheritance-{}", std::process::id())
            .encode_utf16()
            .chain([0])
            .collect::<Vec<_>>();
        let security = PipeSecurity::new(true).unwrap();
        // SAFETY: unique fixture name and live security attributes.
        let raw = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_MESSAGE,
                1,
                4096,
                4096,
                0,
                security.as_ptr(),
            )
        };
        assert_ne!(raw, INVALID_HANDLE_VALUE);
        // SAFETY: successful creation transfers a fresh owned handle.
        let server = unsafe { OwnedHandle::from_raw_handle(raw) };
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "win32::security::tests::server_pipe_does_not_outlive_parent_when_child_is_running",
            ])
            .env(FIXTURE, "1")
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .unwrap();
        drop(server);
        // SAFETY: the same unique, terminated fixture name is used. No user pipe is touched.
        let probe = unsafe {
            CreateFileW(
                name.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                0,
                null(),
                OPEN_EXISTING,
                0,
                null_mut(),
            )
        };
        let absent = if probe == INVALID_HANDLE_VALUE {
            io::Error::last_os_error().raw_os_error() == Some(ERROR_FILE_NOT_FOUND as i32)
        } else {
            // SAFETY: a successful probe transfers an owned client handle.
            drop(unsafe { OwnedHandle::from_raw_handle(probe) });
            false
        };
        let alive = child.try_wait().unwrap().is_none();
        let _ = child.kill();
        let _ = child.wait();
        assert!(alive, "child must still be running at the probe");
        assert!(
            absent,
            "child retained the parent's named pipe server endpoint"
        );
    }

    #[test]
    fn legacy_security_descriptor_is_valid_and_owned() {
        let default = PipeSecurity::new(false).unwrap();
        assert!(default.as_ptr().is_null());
        let policy = PipeSecurity::new(true).unwrap();
        let attributes = policy.attributes.as_ref().unwrap();
        assert_eq!(attributes.bInheritHandle, 0);
        assert!(!attributes.lpSecurityDescriptor.is_null());
        assert_eq!(
            attributes.nLength as usize,
            size_of::<SECURITY_ATTRIBUTES>()
        );
    }
}
