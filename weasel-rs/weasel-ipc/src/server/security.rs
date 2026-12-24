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

pub(super) struct PipeSecurity {
    attributes: Option<SECURITY_ATTRIBUTES>,
    _descriptor: Option<Descriptor>,
}

impl PipeSecurity {
    pub(super) fn new(weasel: bool) -> io::Result<Self> {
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
                bInheritHandle: 1,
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
    fn legacy_security_descriptor_is_valid_and_owned() {
        let default = PipeSecurity::new(false).unwrap();
        assert!(default.as_ptr().is_null());
        let policy = PipeSecurity::new(true).unwrap();
        let attributes = policy.attributes.as_ref().unwrap();
        assert_ne!(attributes.bInheritHandle, 0);
        assert!(!attributes.lpSecurityDescriptor.is_null());
        assert_eq!(
            attributes.nLength as usize,
            size_of::<SECURITY_ATTRIBUTES>()
        );
    }
}
