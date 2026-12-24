use std::{io, path::PathBuf};
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
use windows_sys::Win32::System::SystemInformation::{
    GetSystemDirectoryW, IMAGE_FILE_MACHINE_AMD64, IMAGE_FILE_MACHINE_ARM64, OSVERSIONINFOW,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, IsWow64Process2};

pub fn user_ui_language() -> u16 {
    // SAFETY: this read-only Win32 query takes no pointers.
    unsafe { GetUserDefaultUILanguage() }
}

pub fn system_directory() -> io::Result<PathBuf> {
    let mut path = [0u16; 260];
    // SAFETY: path is writable for the supplied number of UTF-16 code units.
    let count = unsafe { GetSystemDirectoryW(path.as_mut_ptr(), 260) } as usize;
    if count == 0 {
        return Err(io::Error::last_os_error());
    }
    if count >= path.len() {
        return Err(io::Error::other("Windows system directory is too long"));
    }
    use std::os::windows::ffi::OsStringExt;
    Ok(PathBuf::from(std::ffi::OsString::from_wide(&path[..count])))
}

pub fn native_package_arch_matches() -> io::Result<bool> {
    let mut process_machine = 0;
    let mut native_machine = 0;
    // SAFETY: the pseudo-handle is valid and both outputs are writable.
    if unsafe {
        IsWow64Process2(
            GetCurrentProcess(),
            &mut process_machine,
            &mut native_machine,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(match native_machine {
        IMAGE_FILE_MACHINE_AMD64 => cfg!(target_arch = "x86_64"),
        IMAGE_FILE_MACHINE_ARM64 => cfg!(target_arch = "aarch64"),
        _ => false,
    })
}

#[link(name = "ntdll")]
unsafe extern "system" {
    fn RtlGetVersion(version: *mut OSVERSIONINFOW) -> i32;
}

pub fn version() -> io::Result<(u32, u32, u32)> {
    let mut version = OSVERSIONINFOW {
        dwOSVersionInfoSize: u32::try_from(std::mem::size_of::<OSVERSIONINFOW>())
            .expect("version structure size"),
        ..Default::default()
    };
    // SAFETY: structure initialized with correct size; reports the actual OS version.
    if unsafe { RtlGetVersion(&mut version) } < 0 {
        return Err(io::Error::other("could not determine Windows version"));
    }
    Ok((
        version.dwMajorVersion,
        version.dwMinorVersion,
        version.dwBuildNumber,
    ))
}
