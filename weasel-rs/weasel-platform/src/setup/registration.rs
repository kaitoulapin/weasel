//! TSF registration for the native and guest architectures.
use super::{NativeExit, Privilege, Registration, terminated};
use crate::{process::Sta, registry::CurrentUserKey};
use std::{
    ffi::{OsStr, OsString, c_void},
    fs, io,
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::Command,
    ptr::null_mut,
};
use windows::{
    Win32::{
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
        UI::TextServices::{CLSID_TF_InputProcessorProfiles, ITfInputProcessorProfiles},
    },
    core::GUID,
};
use windows_registry::{HSTRING, LOCAL_MACHINE};
use windows_sys::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND},
        Storage::FileSystem::{
            CopyFileW, DeleteFileW, MOVEFILE_DELAY_UNTIL_REBOOT, MOVEFILE_REPLACE_EXISTING,
            MoveFileExW, Wow64DisableWow64FsRedirection, Wow64RevertWow64FsRedirection,
        },
        System::{
            Environment::ExpandEnvironmentStringsW,
            LibraryLoader::{GetModuleHandleW, GetProcAddress},
            Registry::{
                HKEY_LOCAL_MACHINE, KEY_SET_VALUE, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
                RegDeleteKeyExW,
            },
            SystemInformation::{
                GetSystemWindowsDirectoryW, GetSystemWow64DirectoryW, IMAGE_FILE_MACHINE_ARM64,
                IMAGE_FILE_MACHINE_ARMNT, IMAGE_FILE_MACHINE_I386,
            },
            Threading::{CREATE_NO_WINDOW, GetCurrentProcess, IsWow64Process2},
        },
    },
    w,
};

const WEASEL_KEY: &str = r"Software\Rime\Weasel";
const WER_KEY: &str =
    r"SOFTWARE\Microsoft\Windows\Windows Error Reporting\LocalDumps\WeaselServer.exe";
const TEXT_SERVICE: GUID = GUID::from_u128(0xa3f4cded_b1e9_41ee_9ca6_7b4d0de6cb0a);
const PROFILE: GUID = GUID::from_u128(0x3d02cab6_2b8e_4781_ba20_1c9267529467);
const PROFILES: [(u16, &str); 5] = [
    (0x0804, "hans"),
    (0x0404, "hant"),
    (0x0c04, "hongkong"),
    (0x1404, "macau"),
    (0x1004, "singapore"),
];

fn profile_name(language: u16) -> Option<&'static str> {
    PROFILES
        .iter()
        .find(|&(id, _)| *id == language)
        .map(|&(_, name)| name)
}

fn saved_from(key: &CurrentUserKey) -> u16 {
    if let Ok(Some(name)) = key.read("Profile")
        && let Some(&(id, _)) = PROFILES.iter().find(|&&(_, profile)| profile == name)
    {
        return id;
    }
    if key.read_dword("Hant").ok().flatten().unwrap_or(0) != 0 {
        0x0404
    } else {
        0x0804
    }
}

pub(super) fn saved_language() -> u16 {
    saved_from(&CurrentUserKey::new(WEASEL_KEY).expect("static registry path"))
}

#[derive(Debug, PartialEq, Eq)]
struct Target {
    access: PathBuf,
    canonical: PathBuf,
    suffix: &'static str,
    arm64x: bool,
}

impl Target {
    fn new(access: PathBuf, canonical: PathBuf, suffix: &'static str, arm64x: bool) -> Self {
        Self {
            access,
            canonical,
            suffix,
            arm64x,
        }
    }
}

fn directory(query: unsafe extern "system" fn(*mut u16, u32) -> u32) -> io::Result<PathBuf> {
    let mut buf = [0u16; 260];
    // SAFETY: the caller supplies a system directory query with this ABI;
    // the complete buffer is writable for the supplied count.
    let length = unsafe { query(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if length == 0 || length >= buf.len() {
        return Err(io::Error::other(
            "Cannot determine Windows system directory",
        ));
    }
    Ok(OsString::from_wide(&buf[..length]).into())
}

fn arm32_directory() -> Option<PathBuf> {
    // These exports are optional on older Windows releases. Do not create a
    // hard loader dependency on them.
    type Supported = unsafe extern "system" fn(u16, *mut i32) -> i32;
    type Directory = unsafe extern "system" fn(*mut u16, u32, u16) -> u32;
    // SAFETY: the literal names are terminated and module handles refer to
    // already-loaded Windows system DLLs. The documented ABI matches each type.
    let (supported, directory): (Supported, Directory) = unsafe {
        let kernel32 = GetModuleHandleW(w!("kernel32.dll"));
        let kernelbase = GetModuleHandleW(w!("kernelbase.dll"));
        if kernel32.is_null() || kernelbase.is_null() {
            return None;
        }
        let supported = GetProcAddress(kernel32, c"IsWow64GuestMachineSupported".as_ptr().cast())?;
        let directory = GetProcAddress(kernelbase, c"GetSystemWow64Directory2W".as_ptr().cast())?;
        (
            std::mem::transmute::<unsafe extern "system" fn() -> isize, Supported>(supported),
            std::mem::transmute::<unsafe extern "system" fn() -> isize, Directory>(directory),
        )
    };
    let mut arm32 = 0;
    let mut buf = [0u16; 260];
    // SAFETY: both calls use writable output buffers and the supported guest machine.
    if unsafe { supported(IMAGE_FILE_MACHINE_ARMNT, &mut arm32) } != 0 || arm32 == 0 {
        return None;
    }
    // SAFETY: buffer and capacity match the documented function contract.
    let length =
        unsafe { directory(buf.as_mut_ptr(), buf.len() as u32, IMAGE_FILE_MACHINE_ARMNT) } as usize;
    (length > 0 && length < buf.len()).then(|| OsString::from_wide(&buf[..length]).into())
}

fn target_plan(
    windows: &Path,
    x86: Option<PathBuf>,
    arm32: Option<PathBuf>,
    native: u16,
    wow64: bool,
) -> Vec<Target> {
    let canonical = windows.join("System32");
    if native == IMAGE_FILE_MACHINE_I386 {
        return vec![Target::new(canonical.clone(), canonical, "", false)];
    }
    let native_access = if wow64 {
        windows.join("Sysnative")
    } else {
        canonical.clone()
    };
    let x86 = x86.expect("64-bit host has an x86 system directory");
    let mut targets = vec![Target::new(x86.clone(), x86, "", false)];
    if native == IMAGE_FILE_MACHINE_ARM64 {
        if let Some(arm32) = arm32 {
            targets.push(Target::new(arm32.clone(), arm32, "ARM", false));
        }
        targets.push(Target::new(native_access, canonical, "ARM64X", true));
    } else {
        targets.push(Target::new(native_access, canonical, "x64", false));
    }
    targets
}

fn system_targets() -> io::Result<Vec<Target>> {
    let mut process = 0;
    let mut native = 0;
    // SAFETY: valid current process pseudo-handle and writable machine outputs.
    if unsafe { IsWow64Process2(GetCurrentProcess(), &mut process, &mut native) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let windows = directory(GetSystemWindowsDirectoryW)?;
    let x86 = if native == IMAGE_FILE_MACHINE_I386 {
        None
    } else {
        Some(directory(GetSystemWow64DirectoryW)?)
    };
    let arm32 = if native == IMAGE_FILE_MACHINE_ARM64 {
        arm32_directory()
    } else {
        None
    };
    Ok(target_plan(
        &windows,
        x86,
        arm32,
        native,
        cfg!(target_pointer_width = "32"),
    ))
}

fn suffix_path(path: &Path, suffix: &str) -> PathBuf {
    let mut result = path.as_os_str().to_owned();
    result.push(suffix);
    result.into()
}

// A WOW64 filesystem redirection change belongs to the calling thread and
// must be restored even if queueing a retired DLL fails.
struct Redirection(*mut c_void);

impl Redirection {
    fn disable() -> io::Result<Self> {
        let mut previous = null_mut();
        // SAFETY: output storage receives the thread's prior redirection state.
        if unsafe { Wow64DisableWow64FsRedirection(&mut previous) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(previous))
    }

    fn restore(self) -> io::Result<()> {
        // SAFETY: this consumes the guard and uses the prior state exactly once.
        let result = unsafe { Wow64RevertWow64FsRedirection(self.0) };
        std::mem::forget(self);
        if result == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
}

impl Drop for Redirection {
    fn drop(&mut self) {
        // SAFETY: destructor runs on the thread that created the private guard.
        unsafe {
            Wow64RevertWow64FsRedirection(self.0);
        }
    }
}

fn move_file(source: &Path, destination: Option<&Path>, flags: u32) -> io::Result<()> {
    let source = terminated(source.as_os_str())?;
    let destination = destination
        .map(|path| terminated(path.as_os_str()))
        .transpose()?;
    // SAFETY: strings are terminated and live until the call returns; null
    // destination is used only for MOVEFILE_DELAY_UNTIL_REBOOT.
    if unsafe {
        MoveFileExW(
            source.as_ptr(),
            destination
                .as_ref()
                .map_or(std::ptr::null(), |path| path.as_ptr()),
            flags,
        )
    } == 0
    {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn retire_file(file: &Path, canonical: &Path) -> io::Result<()> {
    retire_file_with(file, canonical, queue_retired_file)
}

fn queue_retired_file(pending: &Path, redirected: bool) -> io::Result<()> {
    if redirected {
        let redirection = Redirection::disable()?;
        let queued = move_file(pending, None, MOVEFILE_DELAY_UNTIL_REBOOT);
        let restored = redirection.restore();
        queued.and(restored)
    } else {
        move_file(pending, None, MOVEFILE_DELAY_UNTIL_REBOOT)
    }
}

fn retire_file_with(
    file: &Path,
    canonical: &Path,
    queue: impl FnOnce(&Path, bool) -> io::Result<()>,
) -> io::Result<()> {
    let path = terminated(file.as_os_str())?;
    // SAFETY: the validated NUL-terminated filename is live for DeleteFileW.
    if unsafe { DeleteFileW(path.as_ptr()) } != 0 {
        return Ok(());
    }
    let mut error = io::Error::last_os_error();
    if matches!(
        error.raw_os_error().map(i32::cast_unsigned),
        Some(ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND)
    ) {
        return Ok(());
    }
    for slot in 0..10 {
        let suffix = format!(".old.{slot}");
        match move_file(
            file,
            Some(&suffix_path(file, &suffix)),
            MOVEFILE_REPLACE_EXISTING,
        ) {
            Ok(()) => {
                let pending = suffix_path(canonical, &suffix);
                return queue(&pending, file != canonical);
            }
            Err(next) => error = next,
        }
    }
    Err(error)
}

fn copy_once(source: &Path, destination: &Path) -> io::Result<()> {
    let from = terminated(source.as_os_str())?;
    let to = terminated(destination.as_os_str())?;
    // SAFETY: both validated NUL-terminated paths remain live throughout the call.
    if unsafe { CopyFileW(from.as_ptr(), to.as_ptr(), 0) } == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn copy_file(source: &Path, destination: &Path, canonical: &Path) -> io::Result<()> {
    if copy_once(source, destination).is_ok() {
        return Ok(());
    }
    retire_file(destination, canonical)?;
    copy_once(source, destination)
}

fn enable_profile(language: u16, enable: bool) {
    // SAFETY: register() owns an STA for this thread. Interface and GUIDs are
    // valid during the calls; failures remain best-effort as before.
    unsafe {
        if let Ok(profiles) = CoCreateInstance::<_, ITfInputProcessorProfiles>(
            &CLSID_TF_InputProcessorProfiles,
            None,
            CLSCTX_INPROC_SERVER,
        ) {
            if enable {
                let _ = profiles.EnableLanguageProfile(&TEXT_SERVICE, language, &PROFILE, true);
                let _ = profiles.EnableLanguageProfileByDefault(
                    &TEXT_SERVICE,
                    language,
                    &PROFILE,
                    true,
                );
            } else {
                let _ = profiles.RemoveLanguageProfile(&TEXT_SERVICE, language, &PROFILE);
            }
        }
    }
}

fn registrar(target: &Target, profile: &str, install: bool) -> Command {
    let mut command = Command::new(target.access.join("regsvr32.exe"));
    command.arg("/s");
    if !install {
        command.arg("/u");
    }
    command
        .arg(target.canonical.join("weasel.dll"))
        .env("TEXTSERVICE_PROFILE", profile)
        .creation_flags(CREATE_NO_WINDOW);
    command
}

fn register_dll(target: &Target, profile: &str, install: bool) -> io::Result<()> {
    let status = registrar(target, profile, install).status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("regsvr32 failed ({status})")))
    }
}

fn components(target: &Target) -> impl Iterator<Item = (String, &'static str)> {
    let extra = if target.arm64x {
        ["weaselARM64.dll", "weaselx64.dll"].as_slice()
    } else {
        [].as_slice()
    };
    extra
        .iter()
        .map(|&name| (name.to_owned(), name))
        .chain(std::iter::once((
            format!("weasel{}.dll", target.suffix),
            "weasel.dll",
        )))
}

fn preflight(directory: &Path, targets: &[Target]) -> io::Result<()> {
    for target in targets {
        for (source, _) in components(target) {
            if !directory.join(source).is_file() {
                return Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    "Missing TSF installation files",
                ));
            }
        }
    }
    Ok(())
}

fn write_metadata(directory: &Path, profile: &str, language: u16) -> io::Result<()> {
    let machine = LOCAL_MACHINE
        .options()
        .access(KEY_SET_VALUE)
        .wow64_32()
        .create()
        .open(WEASEL_KEY)?;
    let user = CurrentUserKey::new(WEASEL_KEY)?;
    persist_metadata(&machine, &user, directory, profile, language)
}

fn persist_metadata(
    machine: &windows_registry::Key,
    user: &CurrentUserKey,
    directory: &Path,
    profile: &str,
    language: u16,
) -> io::Result<()> {
    let root = HSTRING::from_wide(&directory.as_os_str().encode_wide().collect::<Vec<_>>());
    machine.set_hstring("WeaselRoot", &root)?;
    machine.set_string("ServerExecutable", "WeaselServer.exe")?;
    user.write("Profile", profile)?;
    user.write_dword("Hant", u32::from(language == 0x0404))
}

fn configure_crash_dumps() {
    if let Ok(key) = LOCAL_MACHINE
        .options()
        .access(KEY_SET_VALUE)
        .wow64_64()
        .create()
        .open(WER_KEY)
    {
        let mut temp = [0u16; 260];
        // SAFETY: the literal is NUL-terminated; destination is writable.
        let length = unsafe {
            ExpandEnvironmentStringsW(
                w!("%TEMP%\\rime.weasel"),
                temp.as_mut_ptr(),
                temp.len() as u32,
            )
        } as usize;
        if length > 0 && length <= temp.len() {
            let folder = OsString::from_wide(&temp[..length - 1]);
            let _ = fs::create_dir_all(&folder);
            let _ = key.set_hstring("DumpFolder", &HSTRING::from_wide(&temp[..length - 1]));
        }
        let _ = key.set_u32("DumpType", 0);
        let _ = key.set_u32("CustomDumpFlags", 0);
        let _ = key.set_u32("DumpCount", 10);
    }
}

fn install(language: u16, profile: &str) -> io::Result<()> {
    let exe = std::env::current_exe()?;
    let directory = exe
        .parent()
        .ok_or_else(|| io::Error::other("Cannot determine executable directory"))?;
    let targets = system_targets()?;
    preflight(directory, &targets)?;
    for target in &targets {
        for (source, destination) in components(target) {
            copy_file(
                &directory.join(source),
                &target.access.join(destination),
                &target.canonical.join(destination),
            )?;
        }
        register_dll(target, profile, true)?;
    }
    enable_profile(language, true);
    write_metadata(directory, profile, language)?;
    configure_crash_dumps();
    Ok(())
}

fn cleanup_metadata() {
    // Use the nonrecursive operation from the old installer. In particular,
    // do not recursively remove Software\Rime or unrelated subkeys.
    for (path, view) in [
        (WEASEL_KEY, KEY_WOW64_32KEY),
        (r"Software\Rime", KEY_WOW64_32KEY),
        (WER_KEY, KEY_WOW64_64KEY),
    ] {
        let path = terminated(OsStr::new(path)).expect("static registry path");
        // SAFETY: valid predefined key, terminating path, and one explicit view.
        unsafe {
            RegDeleteKeyExW(HKEY_LOCAL_MACHINE, path.as_ptr(), view, 0);
        }
    }
}

fn uninstall(language: u16, profile: &str, clean_legacy: bool) -> io::Result<()> {
    enable_profile(language, false);
    let mut failure = None;
    let mut record = |result: io::Result<()>| {
        if let Err(error) = result {
            eprintln!("Remove TSF component: {error}");
            failure = Some(error);
        }
    };
    for target in system_targets()? {
        if target.access.join("weasel.dll").try_exists()? {
            record(register_dll(&target, profile, false));
        }
        record(retire_file(
            &target.access.join("weasel.dll"),
            &target.canonical.join("weasel.dll"),
        ));
        if target.arm64x {
            for component in ["weaselARM64", "weaselx64"] {
                for extension in if clean_legacy {
                    ["dll", "ime"].as_slice()
                } else {
                    ["dll"].as_slice()
                } {
                    let name = format!("{component}.{extension}");
                    record(retire_file(
                        &target.access.join(&name),
                        &target.canonical.join(&name),
                    ));
                }
            }
        }
        if clean_legacy {
            record(retire_file(
                &target.access.join("weasel.ime"),
                &target.canonical.join("weasel.ime"),
            ));
        }
    }
    cleanup_metadata();
    failure.map_or(Ok(()), Err)
}

pub(super) fn register(language: u16, action: Registration) -> Result<(), NativeExit> {
    let Some(profile) = profile_name(language) else {
        return NativeExit::check(1);
    };
    if super::privilege() != Privilege::Administrator {
        return NativeExit::check(1);
    }
    let _apartment = match Sta::new() {
        Ok(apartment) => apartment,
        Err(error) => {
            eprintln!(
                "Initialize COM failed: HRESULT 0x{:08X}",
                error.cast_unsigned()
            );
            return NativeExit::check(1);
        }
    };
    let result = match action {
        Registration::Install => install(language, profile),
        Registration::Uninstall { clean_legacy } => uninstall(language, profile, clean_legacy),
    };
    match result {
        Ok(()) => Ok(()),
        Err(error) => {
            eprintln!("Native TSF setup: {error}");
            NativeExit::check(1)
        }
    }
}

#[cfg(test)]
mod tests;
