#[path = "../version.rs"]
mod version;

fn main() {
    version::check();
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        use weasel_resource_build::{Catalog, Target};
        let catalog = Catalog::for_cargo().expect("load shared icon manifest");
        let mut resources = winresource::WindowsResource::new();
        for icon in catalog.embedded(Target::Renderer) {
            resources
                .set_icon_with_id(icon.path.to_str().expect("icon path"), &icon.id.to_string());
        }
        resources
            .set("FileDescription", "Weasel independent renderer")
            .compile_for("weasel-renderer")
            .expect("compile renderer resources");
    }
}
