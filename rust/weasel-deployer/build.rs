use std::{env, fs, path::PathBuf};

#[path = "../version.rs"]
mod version;

fn main() {
    version::check();
    // Native object contents are not fingerprinted by cargo rustc's
    // -Clink-arg values. Xmake supplies the files that can change in place.
    const LINK_INPUTS: &str = "WEASEL_DEPLOYER_LINK_INPUTS";
    println!("cargo:rerun-if-env-changed={LINK_INPUTS}");
    if let Some(manifest) = env::var_os(LINK_INPUTS) {
        let manifest = PathBuf::from(manifest);
        println!("cargo:rerun-if-changed={}", manifest.display());
        let contents = fs::read_to_string(manifest).expect("read Deployer native link inputs");
        for input in contents.lines() {
            println!("cargo:rerun-if-changed={input}");
        }
    }
    #[cfg(feature = "deploy-cli")]
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_cli_icon();
    }
}

#[cfg(feature = "deploy-cli")]
fn embed_cli_icon() {
    use winresource::{VersionInfo, WindowsResource};

    const ICON: &str = "../../resource/weasel.ico";
    println!("cargo:rerun-if-changed={ICON}");
    println!("cargo:rerun-if-env-changed=WEASEL_BUILD_VERSION");

    // Keep Explorer's version in sync with the CLI's --version. The optional
    // revision hash is a product-version suffix, not a Win32 version component.
    let version = env::var("WEASEL_BUILD_VERSION")
        .unwrap_or_else(|_| include_str!("../../VERSION").trim().to_owned());
    let mut components = [0u16; 4];
    for (component, value) in components.iter_mut().zip(version.split('.')) {
        *component = value.parse().expect("invalid Weasel version component");
    }
    let [major, minor, patch, build] = components;
    let file_version = format!("{major}.{minor}.{patch}.{build}");
    let fixed = components.into_iter().fold(0u64, |version, component| {
        (version << 16) | u64::from(component)
    });

    WindowsResource::new()
        .set_icon(ICON)
        .set("FileDescription", "Weasel deployment CLI")
        .set("FileVersion", &file_version)
        .set("ProductVersion", &version)
        .set_version_info(VersionInfo::FILEVERSION, fixed)
        .set_version_info(VersionInfo::PRODUCTVERSION, fixed)
        // The compatibility EXE already has its own C++ resource script.
        .compile_for("weasel-config")
        .expect("could not compile the weasel-config icon");
}
