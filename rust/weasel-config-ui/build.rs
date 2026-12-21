#[path = "../version.rs"]
mod version;

fn main() {
    version::check();
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        const ICON: &str = "../../resource/weasel.ico";
        println!("cargo:rerun-if-changed={ICON}");
        // GPUI also looks up application icon resource ID 1 for its window.
        winresource::WindowsResource::new()
            .set_icon(ICON)
            .set("FileDescription", "Weasel settings")
            .compile_for("weasel-config-ui")
            .expect("could not compile the Weasel settings icon");
    }
}
