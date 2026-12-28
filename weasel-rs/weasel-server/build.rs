#[path = "../version.rs"]
mod version;

fn main() {
    version::check();
    #[cfg(feature = "desktop-host")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        use std::{
            env, fs,
            path::{Path, PathBuf},
        };
        use weasel_resource_build::{Catalog, ServerResources, Target};
        let path = Path::new("resources.toml");
        println!("cargo:rerun-if-changed={}", path.display());
        println!("cargo:rerun-if-changed=weasel-server.manifest");
        println!("cargo:rerun-if-env-changed=WEASEL_BUILD_VERSION");
        println!("cargo:rerun-if-env-changed=WEASEL_WINSPARKLE_SDK_DIR");
        let catalog = Catalog::for_cargo().expect("shared icon catalog");
        let metadata = ServerResources::load(path).expect("server metadata");
        let product = env::var("WEASEL_BUILD_VERSION")
            .unwrap_or_else(|_| env!("CARGO_PKG_VERSION").to_owned());
        let numeric = product.split('.').take(4).collect::<Vec<_>>();
        let mut parts = [0u16; 4];
        for (part, value) in parts.iter_mut().zip(numeric) {
            *part = value.parse().unwrap_or(0);
        }
        let [major, minor, patch, build] = parts;
        let version = format!("{major}.{minor}.{patch}.{build}");
        println!("cargo:rustc-env=WEASEL_NUMERIC_BUILD_VERSION={version}");
        let mut rc = format!(
            "#define VERSION_MAJOR {major}\n#define VERSION_MINOR {minor}\n#define VERSION_PATCH {patch}\n#define VERSION_BUILD {build}\n#define FILE_VERSION {version}\n#define PRODUCT_VERSION {product}\n"
        );
        let icons: String = catalog
            .embedded(Target::Server)
            .into_iter()
            .map(|icon| {
                let path = env::current_dir().unwrap().join(icon.path);
                format!(
                    "{} ICON \"{}\"\n",
                    icon.id,
                    path.to_string_lossy().replace('\\', "\\\\")
                )
            })
            .collect();
        rc.push_str(
            &metadata
                .render_rc()
                .replace("#include <weasel_icons_server.rc.inc>", &icons),
        );
        rc.push_str("\nLANGUAGE 0, 0\n1 24 \"weasel-server.manifest\"\n");
        let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("weasel_server.rc");
        fs::write(&out, rc).expect("write RC");
        winresource::WindowsResource::new()
            .set_resource_file(out.to_str().unwrap())
            .compile_for("WeaselServer")
            .expect("compile server resources");
        let sparkle =
            PathBuf::from(env::var_os("WEASEL_WINSPARKLE_SDK_DIR").expect("WinSparkle SDK path"));
        println!(
            "cargo:rustc-link-search=native={}",
            sparkle.join("lib").display()
        );
        println!("cargo:rustc-link-lib=dylib=WinSparkle");
        println!("cargo:rustc-link-arg-bin=WeaselServer=/ENTRY:wWinMainCRTStartup");
        println!("cargo:rustc-link-arg-bin=WeaselServer=/MANIFEST:NO");
    }
}
