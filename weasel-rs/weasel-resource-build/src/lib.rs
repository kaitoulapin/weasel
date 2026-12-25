//! Build-time icon catalog. Never linked into a shipped application.
mod server;
use serde::Deserialize;
pub use server::ServerResources;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    fs, io,
    path::{Component, Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Ord, PartialOrd)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    Server,
    Tsf,
    ConfigCli,
    ConfigUi,
    Renderer,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Icon {
    id: u16,
    file: String,
    targets: Vec<Target>,
    #[serde(default)]
    target_ids: BTreeMap<Target, u16>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    icons: BTreeMap<String, Icon>,
}

pub struct Catalog {
    manifest: Manifest,
    root: PathBuf,
}

pub struct EmbeddedIcon {
    pub id: u16,
    pub path: PathBuf,
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

impl Catalog {
    pub fn load(path: &Path) -> io::Result<Self> {
        let root = path
            .parent()
            .ok_or_else(|| invalid("icon catalog has no parent"))?;
        let manifest: Manifest = toml::from_str(&fs::read_to_string(path)?)
            .map_err(|error| invalid(format!("invalid icon catalog: {error}")))?;
        let catalog = Self {
            manifest,
            root: root.to_path_buf(),
        };
        catalog.validate()?;
        Ok(catalog)
    }

    /// Cargo consumers resolve paths relative to their source crate, not their
    /// output directory. All of them use the same repository catalog.
    pub fn for_cargo() -> io::Result<Self> {
        let manifest = Path::new("../../resource/icons.toml");
        println!("cargo:rerun-if-changed={}", manifest.display());
        let catalog = Self::load(manifest)?;
        for icon in catalog.manifest.icons.values() {
            println!(
                "cargo:rerun-if-changed={}",
                catalog.root.join(&icon.file).display()
            );
        }
        Ok(catalog)
    }

    fn validate(&self) -> io::Result<()> {
        let mut ids = BTreeSet::new();
        let mut target_ids = BTreeSet::new();
        if self.manifest.icons.is_empty() {
            return Err(invalid("empty icon catalog"));
        }
        for (name, icon) in &self.manifest.icons {
            if name.is_empty()
                || !name.as_bytes()[0].is_ascii_lowercase()
                || !name
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
            {
                return Err(invalid(format!("invalid icon identifier {name}")));
            }
            if icon.id == 0 || !ids.insert(icon.id) {
                return Err(invalid(format!("duplicate or zero icon ID: {name}")));
            }
            let mut parts = Path::new(&icon.file).components();
            if !matches!(parts.next(), Some(Component::Normal(_)))
                || parts.next().is_some()
                || !icon.file.ends_with(".ico")
                || !icon
                    .file
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'))
                || !self.root.join(&icon.file).is_file()
            {
                return Err(invalid(format!(
                    "missing or invalid icon file: {}",
                    icon.file
                )));
            }
            let targets: BTreeSet<_> = icon.targets.iter().copied().collect();
            if targets.is_empty()
                || targets.len() != icon.targets.len()
                || !icon
                    .target_ids
                    .keys()
                    .all(|target| targets.contains(target))
            {
                return Err(invalid(format!("invalid target list for {name}")));
            }
            for target in targets {
                let id = icon.target_ids.get(&target).copied().unwrap_or(icon.id);
                if id == 0 || !target_ids.insert((target, id)) {
                    return Err(invalid(format!("duplicate or zero ID {id} for {target:?}")));
                }
            }
        }
        // The application icon is the only alias. Status icon IDs are a
        // contract with the same C++ renderer in both Server and Config UI.
        for (name, icon) in &self.manifest.icons {
            for (&target, &id) in &icon.target_ids {
                if name != "weasel"
                    || !matches!(target, Target::ConfigCli | Target::ConfigUi)
                    || id != 1
                {
                    return Err(invalid(
                        "only the configuration application icon may use ID 1 as an alias",
                    ));
                }
            }
        }
        Ok(())
    }

    pub fn embedded(&self, target: Target) -> Vec<EmbeddedIcon> {
        let mut icons: Vec<_> = self
            .manifest
            .icons
            .values()
            .filter(|icon| icon.targets.contains(&target))
            .map(|icon| EmbeddedIcon {
                id: icon.target_ids.get(&target).copied().unwrap_or(icon.id),
                path: self.root.join(&icon.file),
            })
            .collect();
        icons.sort_unstable_by_key(|icon| icon.id);
        icons
    }

    pub fn rust_constants(&self) -> String {
        let mut output = String::from("// Generated from resource/icons.toml. Do not edit.\n");
        for (name, icon) in &self.manifest.icons {
            writeln!(
                output,
                "pub const {}: u16 = {};",
                name.to_ascii_uppercase(),
                icon.id
            )
            .unwrap();
        }
        output
    }

    pub fn native_header(&self) -> String {
        let mut output = String::from(
            "// Generated from resource/icons.toml. Do not edit.\n#ifndef WEASEL_ICON_IDS_H\n#define WEASEL_ICON_IDS_H\n// NOLINTBEGIN(cppcoreguidelines-macro-to-enum,cppcoreguidelines-macro-usage)\n",
        );
        for (name, icon) in &self.manifest.icons {
            writeln!(
                output,
                "#define IDI_{} {}",
                name.to_ascii_uppercase(),
                icon.id
            )
            .unwrap();
        }
        output.push_str(
            "// NOLINTEND(cppcoreguidelines-macro-to-enum,cppcoreguidelines-macro-usage)\n#endif\n",
        );
        output
    }

    /// RC searches the resource directory passed by Xmake via /I. Keeping
    /// filenames relative avoids absolute, machine-specific paths in output.
    pub fn native_rc(&self, target: Target) -> String {
        let mut output = String::from("// Generated from resource/icons.toml. Do not edit.\n");
        for icon in self.embedded(target) {
            let filename = icon
                .path
                .file_name()
                .expect("validated icon")
                .to_str()
                .expect("ASCII icon filename");
            writeln!(output, "{} ICON \"{filename}\"", icon.id).unwrap();
        }
        output
    }

    pub fn write_native(&self, out: &Path) -> io::Result<()> {
        fs::create_dir_all(out)?;
        fs::write(out.join("weasel_icon_ids.h"), self.native_header())?;
        fs::write(
            out.join("weasel_icons_server.rc.inc"),
            self.native_rc(Target::Server),
        )?;
        fs::write(
            out.join("weasel_icons_tsf.rc.inc"),
            self.native_rc(Target::Tsf),
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_current_native_and_rust_group_ids() {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resource/icons.toml");
        let catalog = Catalog::load(&manifest).unwrap();
        let ids = |target| {
            catalog
                .embedded(target)
                .into_iter()
                .map(|icon| icon.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(Target::Server), [100, 101, 102, 103, 106, 107]);
        assert_eq!(ids(Target::Tsf), [100, 101, 102, 103]);
        assert_eq!(ids(Target::ConfigCli), [1]);
        assert_eq!(ids(Target::ConfigUi), [1, 101, 102, 103, 106, 107]);
        assert_eq!(ids(Target::Renderer), [100, 101, 102, 103, 106, 107]);
        let header = catalog.native_header();
        let begin = header.find("// NOLINTBEGIN(").unwrap();
        let first_id = header.find("#define IDI_").unwrap();
        let end = header.find("// NOLINTEND(").unwrap();
        assert!(begin < first_id && first_id < end);
        assert!(header.contains("#define IDI_ZH 102"));
        assert!(
            catalog
                .rust_constants()
                .contains("pub const ZH: u16 = 102;")
        );
        assert!(
            catalog
                .native_rc(Target::Server)
                .contains("102 ICON \"zh.ico\"")
        );
        assert!(!catalog.native_rc(Target::Tsf).contains("106 ICON"));
    }

    #[test]
    fn rejects_conflicts_and_unknown_fields() {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resource/icons.toml");
        let mut catalog = Catalog::load(&manifest).unwrap();
        catalog.manifest.icons.get_mut("zh").unwrap().id = 101;
        assert!(catalog.validate().is_err());
        catalog.manifest.icons.get_mut("zh").unwrap().id = 102;
        catalog
            .manifest
            .icons
            .get_mut("zh")
            .unwrap()
            .target_ids
            .insert(Target::ConfigUi, 1);
        assert!(catalog.validate().is_err());
        assert!(
            toml::from_str::<Manifest>(
                "[icons.zh]\nid=102\nfile='zh.ico'\ntargets=['server']\ntypo=1"
            )
            .is_err()
        );
    }
}
