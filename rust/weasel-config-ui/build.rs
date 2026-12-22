#[path = "../version.rs"]
mod version;

fn main() {
    version::check();
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        link_native_preview();
        const ICON: &str = "../../resource/weasel.ico";
        const ICON_LICENSE: &str = "assets/fluent/LICENSE";
        println!("cargo:rerun-if-changed={ICON}");
        println!("cargo:rerun-if-changed={ICON_LICENSE}");
        // The real candidate renderer looks up these status icons in the host executable.
        let mut preview_icons = String::new();
        for (id, name) in [
            (101, "en"),
            (102, "zh"),
            (103, "reload"),
            (106, "full"),
            (107, "half"),
        ] {
            let path = format!("../../resource/{name}.ico");
            println!("cargo:rerun-if-changed={path}");
            preview_icons.push_str(&format!("\n{id} ICON \"{path}\""));
        }
        // GPUI also looks up application icon resource ID 1 for its window.
        winresource::WindowsResource::new()
            .set_icon(ICON)
            .set("FileDescription", "Weasel settings")
            .append_rc_content(&format!(r#"FLUENT_ICON_LICENSE RCDATA "{ICON_LICENSE}""#))
            .append_rc_content(&preview_icons)
            .compile_for("weasel-config-ui")
            .expect("could not compile the Weasel settings icon");
    }
}

/// Xmake passes the exact native archives, not a DLL import library. Make
/// changes to native inputs invalidate Cargo's executable even if Rust is unchanged.
fn link_native_preview() {
    const INPUTS: &str = "WEASEL_PREVIEW_LINK_INPUTS";
    println!("cargo:rerun-if-env-changed={INPUTS}");
    let manifest = std::env::var_os(INPUTS)
        .expect("build the native preview and settings UI with xmake build weasel-config-ui");
    let manifest = std::path::PathBuf::from(manifest);
    println!("cargo:rerun-if-changed={}", manifest.display());
    let contents = std::fs::read_to_string(manifest).expect("read native preview link inputs");
    for line in contents.lines() {
        let (kind, value) = line.split_once('=').expect("invalid preview link input");
        match kind {
            "file" => {
                println!("cargo:rerun-if-changed={value}");
                println!("cargo:rustc-link-arg={value}");
            }
            "dir" => println!("cargo:rustc-link-search=native={value}"),
            "system" => println!("cargo:rustc-link-lib={value}"),
            _ => panic!("unknown preview link input kind: {kind}"),
        }
    }
    // Native C++ release objects are compiled with /GL. Emit the final PDB
    // alongside the executable, and discard unreferenced native sections.
    for argument in ["/LTCG", "/DEBUG", "/OPT:REF", "/OPT:ICF"] {
        println!("cargo:rustc-link-arg={argument}");
    }
}
