//! The platform crate owns its native setup dependency. Forward the archive
//! to every binary or test that enables setup, rather than only the CLI.
fn main() {
    println!("cargo:rerun-if-env-changed=WEASEL_SETUP_LIB");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
        || std::env::var_os("CARGO_FEATURE_SETUP").is_none()
    {
        return;
    }

    let archive = std::path::PathBuf::from(
        std::env::var_os("WEASEL_SETUP_LIB")
            .expect("build weasel-config through Xmake to provide the native setup archive"),
    );
    println!("cargo:rerun-if-changed={}", archive.display());
    println!(
        "cargo:rustc-link-search=native={}",
        archive
            .parent()
            .expect("native setup archive directory")
            .display()
    );
    println!(
        "cargo:rustc-link-lib=static:-bundle,+verbatim={}",
        archive
            .file_name()
            .expect("native setup archive name")
            .to_string_lossy()
    );
    for lib in ["shell32", "advapi32", "ole32", "oleaut32", "uuid", "user32"] {
        println!("cargo:rustc-link-lib={lib}");
    }
}
