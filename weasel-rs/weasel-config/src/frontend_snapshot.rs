//! Source-only frontend compilation. Engine deployment is not part of this API.
use std::{collections::BTreeSet, io, path::Path};

use rime_config::{Compiler, FileSource, Node, ResourceSource, legacy_persisted_tree};

use crate::frontend_deploy::rabbit_version_valid;

const LEGACY_BASE: &str = "build/.rabbit/weasel-base.custom";

/// Resolve existing Rime resource names without creating an intermediate YAML
/// file. The .custom suffix keeps the base free from implicit custom patches.
struct FrontendSource(FileSource);

impl ResourceSource for FrontendSource {
    fn load(&self, resource: &str) -> rime_config::Result<Option<String>> {
        self.0.load(if resource == LEGACY_BASE {
            "weasel"
        } else {
            resource
        })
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
        let source = FrontendSource(FileSource::new(user, shared));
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
