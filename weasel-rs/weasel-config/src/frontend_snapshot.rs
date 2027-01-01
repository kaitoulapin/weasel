//! Source-only frontend compilation. Engine deployment is not part of this API.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    io::Write,
    path::Path,
};

pub use rime_config::Node;
use rime_config::{
    Compiler, FileSource, ResourceSource, emit_yaml, legacy_persisted_tree, parse_yaml,
};

use crate::frontend_deploy::rabbit_version_valid;

const LEGACY_BASE: &str = "build/.rabbit/weasel-base.custom";

/// Resolve existing Rime resource names without creating an intermediate YAML
/// file. The .custom suffix keeps the base free from implicit custom patches.
struct FrontendSource {
    files: FileSource,
    overrides: BTreeMap<String, String>,
}
impl FrontendSource {
    fn new(shared: &Path, user: &Path) -> Self {
        Self {
            files: FileSource::new(user, shared),
            overrides: BTreeMap::new(),
        }
    }
}

impl ResourceSource for FrontendSource {
    fn load(&self, resource: &str) -> rime_config::Result<Option<String>> {
        let resource = if resource == LEGACY_BASE {
            "weasel"
        } else {
            resource
        };
        if let Some(text) = self.overrides.get(resource) {
            return Ok(Some(text.clone()));
        }
        self.files.load(resource)
    }
}

/// An immutable pair of frontend configurations and their source dependencies.
#[derive(Clone, Debug)]
pub struct FrontendSnapshot {
    weasel: Node,
    rabbit: Option<Node>,
    dependencies: BTreeSet<String>,
}

impl FrontendSnapshot {
    /// Compile both roots before returning anything to the caller. Existing
    /// user and shared resource directories retain their original precedence.
    pub fn compile(shared: &Path, user: &Path) -> io::Result<Self> {
        Self::compile_staged(shared, user, BTreeMap::new())
    }

    /// Compile proposed patch contents without writing the user's source files.
    pub(crate) fn compile_staged(
        shared: &Path,
        user: &Path,
        overrides: BTreeMap<String, String>,
    ) -> io::Result<Self> {
        let mut source = FrontendSource::new(shared, user);
        source.overrides = overrides;
        let rabbit_exists = source.load("rabbit").map_err(io::Error::other)?.is_some();
        let compiler = Compiler::new(source);
        let stock = compiler.compile("weasel").map_err(io::Error::other)?;
        let weasel = legacy_persisted_tree(&stock.root).map_err(io::Error::other)?;
        if weasel.as_map().is_none() {
            return Err(io::Error::other("invalid Weasel frontend configuration"));
        }
        let mut dependencies = stock.dependencies;
        dependencies.insert("rabbit".into());
        let rabbit = if rabbit_exists {
            let compiled = compiler.compile("rabbit").map_err(io::Error::other)?;
            dependencies.extend(compiled.dependencies);
            let root = legacy_persisted_tree(&compiled.root).map_err(io::Error::other)?;
            if !rabbit_version_valid(
                root.get("rabbit_config_version").and_then(Node::as_str),
                root.get("config_version").and_then(Node::as_str),
            ) {
                return Err(io::Error::other(
                    "invalid Rabbit frontend configuration version",
                ));
            }
            Some(root)
        } else {
            None
        };
        // The virtual baseline is an alias of the actual source, not a file.
        if dependencies.remove(LEGACY_BASE) {
            dependencies.insert("weasel".into());
        }
        Ok(Self {
            weasel,
            rabbit,
            dependencies,
        })
    }

    /// Compile stock configuration separately for safe fallback when Rabbit is invalid.
    pub fn compile_stock(shared: &Path, user: &Path) -> io::Result<Self> {
        let compiler = Compiler::new(FrontendSource::new(shared, user));
        let compiled = compiler.compile("weasel").map_err(io::Error::other)?;
        let weasel = legacy_persisted_tree(&compiled.root).map_err(io::Error::other)?;
        if weasel.as_map().is_none() {
            return Err(io::Error::other("invalid Weasel frontend configuration"));
        }
        Ok(Self {
            weasel,
            rabbit: None,
            dependencies: compiled.dependencies,
        })
    }

    /// Last known good cache from an older frontend, used only after failure.
    /// An orphaned Rabbit cache must not enable extensions.
    pub fn load_legacy(shared: &Path, user: &Path) -> io::Result<Self> {
        let read = |name: &str| -> io::Result<Node> {
            let text = fs::read_to_string(user.join("build").join(name))?;
            let config = parse_yaml(&text).map_err(io::Error::other)?;
            let mut map = config
                .as_map()
                .ok_or_else(|| io::Error::other("invalid cached frontend configuration"))?
                .clone();
            map.remove("__build_info");
            Ok(Node::map(map))
        };
        let weasel =
            read("weasel.yaml").or_else(|_| Self::compile_stock(shared, user).map(|s| s.weasel))?;
        let rabbit = if crate::frontend_deploy::rabbit_source_available(shared, user) {
            read("rabbit.yaml").ok().filter(|node| {
                rabbit_version_valid(
                    node.get("rabbit_config_version").and_then(Node::as_str),
                    node.get("config_version").and_then(Node::as_str),
                )
            })
        } else {
            None
        };
        Ok(Self {
            weasel,
            rabbit,
            dependencies: BTreeSet::new(),
        })
    }

    /// Keep the historic output locations for older frontends and tools.
    /// New readers consume the snapshot directly; native build metadata is
    /// deliberately not fabricated. An old frontend may rebuild these files.
    pub fn publish_legacy(&self, user: &Path) -> io::Result<()> {
        let stock = emit_yaml(&self.weasel).map_err(io::Error::other)?;
        let rabbit = self
            .rabbit
            .as_ref()
            .map(emit_yaml)
            .transpose()
            .map_err(io::Error::other)?;
        let build = user.join("build");
        fs::create_dir_all(&build)?;
        let publish = |name: &str, text: &str| -> io::Result<()> {
            let path = build.join(name);
            if fs::read_to_string(&path).is_ok_and(|previous| previous == text) {
                return Ok(());
            }
            let mut temporary = tempfile::NamedTempFile::new_in(&build)?;
            temporary.write_all(text.as_bytes())?;
            temporary.as_file().sync_all()?;
            temporary.persist(path).map_err(|e| e.error)?;
            Ok(())
        };
        publish("weasel.yaml", &stock)?;
        if let Some(rabbit) = rabbit {
            publish("rabbit.yaml", &rabbit)?;
        }
        Ok(())
    }

    pub fn weasel(&self) -> &Node {
        &self.weasel
    }
    pub fn rabbit(&self) -> Option<&Node> {
        self.rabbit.as_ref()
    }
    pub fn effective(&self) -> &Node {
        self.rabbit.as_ref().unwrap_or(&self.weasel)
    }
    pub fn dependencies(&self) -> &BTreeSet<String> {
        &self.dependencies
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn source_precedence_and_four_layers_do_not_need_a_build_directory() {
        let root = tempfile::tempdir().unwrap();
        let user = root.path().join("user");
        let shared = root.path().join("shared");
        fs::create_dir(&user).unwrap();
        fs::create_dir(&shared).unwrap();
        fs::write(
            shared.join("weasel.yaml"),
            "config_version: 1\nstyle: {x: shared, y: stock}\n",
        )
        .unwrap();
        fs::write(
            user.join("weasel.yaml"),
            "config_version: 2\nstyle: {x: user, y: stock}\n",
        )
        .unwrap();
        fs::write(shared.join("rabbit.yaml"), "__include: build/.rabbit/weasel-base.custom:/\nrabbit_config_version: 1\nstyle: {y: rabbit, z: rabbit}\n__patch: [weasel.custom:/patch?, rabbit.custom:/patch?]\n").unwrap();
        fs::write(
            user.join("weasel.custom.yaml"),
            "patch: {style/y: custom, style/z: stock-custom}\n",
        )
        .unwrap();
        fs::write(
            user.join("rabbit.custom.yaml"),
            "patch: {style/z: rabbit-custom}\n",
        )
        .unwrap();
        let config = FrontendSnapshot::compile(&shared, &user).unwrap();
        assert_eq!(
            config.weasel().get("style/x").and_then(Node::as_str),
            Some("user")
        );
        assert_eq!(
            config.weasel().get("style/y").and_then(Node::as_str),
            Some("custom")
        );
        assert_eq!(
            config.effective().get("style/z").and_then(Node::as_str),
            Some("rabbit-custom")
        );
        assert_eq!(
            config.effective().get("style/y").and_then(Node::as_str),
            Some("custom")
        );
        assert!(!user.join("build").exists());
        assert!(config.dependencies().contains("weasel"));
        assert!(!config.dependencies().contains(LEGACY_BASE));
        fs::remove_file(shared.join("rabbit.yaml")).unwrap();
        let stock = FrontendSnapshot::compile(&shared, &user).unwrap();
        assert!(stock.rabbit().is_none());
        assert_eq!(stock.effective(), stock.weasel());
    }
}
