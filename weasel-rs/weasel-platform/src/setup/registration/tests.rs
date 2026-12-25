use super::*;
use windows_sys::Win32::System::SystemInformation::IMAGE_FILE_MACHINE_AMD64;
#[test]
fn all_profiles_and_target_architectures_preserve_old_mapping() {
    for (id, name) in PROFILES {
        assert_eq!(profile_name(id), Some(name));
    }
    assert_eq!(profile_name(0x0409), None);
    assert!(register(0x0409, Registration::Install).is_err());
    let windows = Path::new(r"C:\Windows");
    let x86 = windows.join("SysWOW64");
    let arm32 = windows.join("SysArm32");
    let plan = |native, wow64, arm| target_plan(windows, Some(x86.clone()), arm, native, wow64);
    let native = plan(IMAGE_FILE_MACHINE_I386, false, None);
    assert_eq!(native.len(), 1);
    assert_eq!(native[0].suffix, "");
    let x64 = plan(IMAGE_FILE_MACHINE_AMD64, false, None);
    assert_eq!(x64[1].access, windows.join("System32"));
    assert_eq!(x64[1].suffix, "x64");
    let wow64 = plan(IMAGE_FILE_MACHINE_AMD64, true, None);
    assert_eq!(wow64[1].access, windows.join("Sysnative"));
    assert_eq!(wow64[1].canonical, windows.join("System32"));
    let arm = plan(IMAGE_FILE_MACHINE_ARM64, false, Some(arm32));
    assert_eq!(
        arm.iter().map(|target| target.suffix).collect::<Vec<_>>(),
        ["", "ARM", "ARM64X"]
    );
    assert_eq!(
        components(&arm[2]).collect::<Vec<_>>(),
        [
            ("weaselARM64.dll".into(), "weaselARM64.dll"),
            ("weaselx64.dll".into(), "weaselx64.dll"),
            ("weaselARM64X.dll".into(), "weasel.dll")
        ]
    );
}

#[test]
fn registration_command_preserves_explicit_arch_and_profile() {
    let target = Target::new(
        r"C:\Windows\Sysnative".into(),
        r"C:\Windows\System32".into(),
        "x64",
        false,
    );
    let command = registrar(&target, "hongkong", false);
    assert_eq!(
        command.get_program(),
        OsStr::new(r"C:\Windows\Sysnative\regsvr32.exe")
    );
    assert_eq!(
        command.get_args().collect::<Vec<_>>(),
        [
            OsStr::new("/s"),
            OsStr::new("/u"),
            OsStr::new(r"C:\Windows\System32\weasel.dll")
        ]
    );
    assert_eq!(
        command.get_envs().collect::<Vec<_>>(),
        [(
            OsStr::new("TEXTSERVICE_PROFILE"),
            Some(OsStr::new("hongkong"))
        )]
    );
}

#[test]
fn isolated_payload_preflight_and_file_operations() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let target = Target::new(root.into(), root.into(), "ARM64X", true);
    assert!(preflight(root, std::slice::from_ref(&target)).is_err());
    for (source, _) in components(&target) {
        fs::write(root.join(source), b"fixture").unwrap();
    }
    preflight(root, std::slice::from_ref(&target)).unwrap();
    let source = root.join("weaselARM64X.dll");
    let dest = root.join("weasel.dll");
    copy_once(&source, &dest).unwrap();
    assert_eq!(fs::read(&dest).unwrap(), b"fixture");
    retire_file_with(&dest, &dest, |_, _| {
        panic!("fixture must not queue reboot work")
    })
    .unwrap();
    assert!(!dest.exists());
    retire_file_with(&dest, &dest, |_, _| {
        panic!("fixture must not queue reboot work")
    })
    .unwrap();
}
#[test]
fn metadata_roundtrip_in_isolated_registry() {
    use std::time::{SystemTime, UNIX_EPOCH};
    let path = format!(
        r"Software\WeaselSetupTest-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    struct Fixture(CurrentUserKey);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = self.0.delete_tree();
        }
    }
    let fixture = Fixture(CurrentUserKey::new(&path).unwrap());
    let key = &fixture.0;
    let machine = windows_registry::CURRENT_USER.create(&path).unwrap();
    assert_eq!(saved_from(key), 0x0804);
    key.write_dword("Hant", 1).unwrap();
    assert_eq!(saved_from(key), 0x0404);
    for (id, name) in PROFILES {
        let directory = Path::new(r"C:\测试\Rabbit IME");
        persist_metadata(&machine, key, directory, name, id).unwrap();
        assert_eq!(
            machine.get_string("WeaselRoot").unwrap(),
            directory.to_str().unwrap()
        );
        assert_eq!(
            machine.get_string("ServerExecutable").unwrap(),
            "WeaselServer.exe"
        );
        assert_eq!(saved_from(key), id);
        assert_eq!(
            key.read_dword("Hant").unwrap(),
            Some(u32::from(id == 0x0404))
        );
    }
    key.write("Profile", "unknown").unwrap();
    key.write_dword("Hant", 1).unwrap();
    assert_eq!(saved_from(key), 0x0404);
}
fn build_fixture(root: &Path, name: &str, source: &str, extra: &[&str]) {
    let source_path = root.join(format!("{name}.rs"));
    fs::write(&source_path, source).unwrap();
    let triple = if cfg!(target_arch = "x86") {
        "i686-pc-windows-msvc"
    } else if cfg!(target_arch = "aarch64") {
        "aarch64-pc-windows-msvc"
    } else {
        "x86_64-pc-windows-msvc"
    };
    let status = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
        .args([
            "--edition",
            "2024",
            "--crate-name",
            "weasel_setup_fixture",
            "--target",
            triple,
        ])
        .args(extra)
        .arg(&source_path)
        .arg("-o")
        .arg(root.join(name))
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .unwrap();
    assert!(status.success(), "could not compile setup fixture: {name}");
}

#[test]
#[ignore = "uses rustc to create isolated DLL and registrar binaries"]
fn real_loaded_dll_retirement_and_registrar_process() {
    use windows_sys::Win32::{
        Foundation::{FreeLibrary, HMODULE},
        System::LibraryLoader::LoadLibraryW,
    };
    let temp = tempfile::tempdir().unwrap();
    let fixtures = temp.path().join("fixtures");
    fs::create_dir(&fixtures).unwrap();
    build_fixture(
        &fixtures,
        "fixture.dll",
        r#"#[unsafe(no_mangle)] pub extern "C" fn isolated_fixture() -> i32 { 1 }"#,
        &["--crate-type", "cdylib"],
    );
    build_fixture(
        &fixtures,
        "regsvr32.exe",
        r#"
#![windows_subsystem = "windows"]
fn main() {
let root = std::env::current_exe().unwrap();
let mut output = std::env::var("TEXTSERVICE_PROFILE").unwrap();
for arg in std::env::args().skip(1) {
    output.push('\n');
    output.push_str(&arg);
}
std::fs::write(root.parent().unwrap().join("registrar-called.txt"), output).unwrap();
}
"#,
        &[],
    );
    let root = temp.path().join("测试 setup");
    fs::create_dir(&root).unwrap();
    let target = Target::new(root.clone(), root.clone(), "x64", false);
    fs::copy(fixtures.join("regsvr32.exe"), root.join("regsvr32.exe")).unwrap();
    let dll = root.join("weasel.dll");
    fs::copy(fixtures.join("fixture.dll"), &dll).unwrap();

    register_dll(&target, "hongkong", true).unwrap();
    assert_eq!(
        fs::read_to_string(root.join("registrar-called.txt")).unwrap(),
        format!("hongkong\n/s\n{}", dll.display())
    );
    register_dll(&target, "singapore", false).unwrap();
    assert_eq!(
        fs::read_to_string(root.join("registrar-called.txt")).unwrap(),
        format!("singapore\n/s\n/u\n{}", dll.display())
    );

    struct Module(HMODULE);
    impl Drop for Module {
        fn drop(&mut self) {
            // SAFETY: this guard owns the module returned by LoadLibraryW.
            unsafe {
                FreeLibrary(self.0);
            }
        }
    }
    let path = terminated(dll.as_os_str()).unwrap();
    // SAFETY: the absolute name is terminated and points to the test-only DLL.
    let module = unsafe { LoadLibraryW(path.as_ptr()) };
    assert!(!module.is_null());
    let _module = Module(module);
    let mut queued = None;
    let canonical = root.join("canonical").join("weasel.dll");
    // The dummy file is live in a loaded module; capture rather than
    // changing the machine's reboot queue or WOW64 redirection state.
    retire_file_with(&dll, &canonical, |pending, redirected| {
        assert!(redirected);
        queued = Some(pending.to_owned());
        Ok(())
    })
    .unwrap();
    assert!(!dll.exists());
    assert_eq!(queued, Some(suffix_path(&canonical, ".old.0")));
    assert!(suffix_path(&dll, ".old.0").exists());
}
