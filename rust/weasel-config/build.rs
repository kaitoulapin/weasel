#[cfg(feature = "deploy-cli")]
use std::env;

#[path = "../version.rs"]
mod version;

fn main() {
    version::check();
    #[cfg(feature = "deploy-cli")]
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_cli_icon();
        link_native_setup();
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
        .compile_for("weasel-config")
        .expect("could not compile the weasel-config icon");
}

#[cfg(feature = "deploy-cli")]
fn link_native_setup() {
    println!("cargo:rerun-if-env-changed=WEASEL_SETUP_LIB");
    let archive = env::var("WEASEL_SETUP_LIB")
        .expect("build weasel-config through Xmake to provide the native setup archive");
    println!("cargo:rerun-if-changed={archive}");
    println!("cargo:rustc-link-arg-bin=weasel-config={archive}");
    for lib in ["shell32", "advapi32", "ole32", "oleaut32", "uuid", "user32"] {
        println!("cargo:rustc-link-arg-bin=weasel-config={lib}.lib");
    }
}
