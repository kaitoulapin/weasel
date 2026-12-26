#[path = "../version.rs"]
mod version;

fn main() {
    version::check();
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        use weasel_resource_build::{Catalog, Target};
        const ICON_LICENSE: &str = "assets/fluent/LICENSE";
        println!("cargo:rerun-if-changed={ICON_LICENSE}");
        let catalog = Catalog::for_cargo().expect("load shared icons");
        let mut resources = winresource::WindowsResource::new();
        for icon in catalog.embedded(Target::ConfigUi) {
            resources
                .set_icon_with_id(icon.path.to_str().expect("icon path"), &icon.id.to_string());
        }
        resources
            .set("FileDescription", "Weasel Settings")
            .append_rc_content(&format!(r#"FLUENT_ICON_LICENSE RCDATA "{ICON_LICENSE}""#))
            .compile_for("weasel-config-ui")
            .expect("could not compile the Weasel settings icon");
    }
}
