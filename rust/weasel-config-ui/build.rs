#[path = "../version.rs"]
mod version;

fn main() {
    version::check();
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        const ICON: &str = "../../resource/weasel.ico";
        const ICON_LICENSE: &str = "assets/fluent/LICENSE";
        println!("cargo:rerun-if-changed={ICON}");
        println!("cargo:rerun-if-changed={ICON_LICENSE}");
        // GPUI also looks up application icon resource ID 1 for its window.
        winresource::WindowsResource::new()
            .set_icon(ICON)
            .set("FileDescription", "Weasel settings")
            .append_rc_content(&format!(r#"FLUENT_ICON_LICENSE RCDATA "{ICON_LICENSE}""#))
            .compile_for("weasel-config-ui")
            .expect("could not compile the Weasel settings icon");
    }
}
