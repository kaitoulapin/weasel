#[path = "../version.rs"]
mod version;

fn main() {
    version::check();
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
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
