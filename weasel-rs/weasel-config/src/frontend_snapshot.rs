//! Source-only frontend compilation. Engine deployment is not part of this API.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    io::Write,
    path::Path,
};

pub use rime_config::Node;
use rime_config::{
    CompilePlan, Compiler, FileSource, ResourceSource, emit_yaml, legacy_persisted_tree, parse_yaml,
};

use crate::frontend_deploy::rabbit_version_valid;

const LEGACY_BASE: &str = "build/.rabbit/weasel-base.custom";
const OVERLAY_FORMAT: &str = "rabbit_defaults_format";

/// Resolve existing Rime resource names without creating intermediate files.
/// The legacy .custom alias is retained only for historical explicit sources.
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

    /// Old standalone and explicitly layered Rabbit sources keep their original
    /// semantics. Only the declared overlay format uses a typed compile plan.
    fn prepare_rabbit(&mut self, raw: String) -> io::Result<bool> {
        let root = parse_yaml(&raw).map_err(io::Error::other)?;
        let map = root
            .as_map()
            .ok_or_else(|| io::Error::other("invalid Rabbit defaults"))?;
        let overlay = match map.get(OVERLAY_FORMAT) {
            None => false,
            Some(format) if format.as_str() == Some("overlay") => {
                if map.contains_key("__include") || map.contains_key("__patch") {
                    return Err(io::Error::other(
                        "Rabbit overlay defaults must not declare root includes or patches",
                    ));
                }
                true
            }
            Some(_) => return Err(io::Error::other("unsupported Rabbit defaults format")),
        };
        self.overrides.insert("rabbit".into(), raw);
        Ok(overlay)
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FrontendKind {
    Weasel,
    Rabbit,
}

impl FrontendKind {
    fn resource(self) -> &'static str {
        match self {
            Self::Weasel => "weasel",
            Self::Rabbit => "rabbit",
        }
    }
}

/// The one active frontend configuration and its real source dependencies.
#[derive(Clone, Debug)]
pub struct FrontendSnapshot {
    root: Node,
    kind: FrontendKind,
    dependencies: BTreeSet<String>,
}

impl FrontendSnapshot {
    /// Compile only the active frontend. Existing user and shared resource
    /// directories retain their original precedence.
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
        let (kind, overlay) = match source.load("rabbit").map_err(io::Error::other)? {
            Some(raw) => (FrontendKind::Rabbit, source.prepare_rabbit(raw)?),
            None => (FrontendKind::Weasel, false),
        };
        let mut snapshot = Self::compile_source(source, kind, overlay)?;
        // The missing source also determines which frontend is active.
        if kind == FrontendKind::Weasel {
            snapshot.dependencies.insert("rabbit".into());
        }
        Ok(snapshot)
    }

    fn compile_source(
        source: FrontendSource,
        kind: FrontendKind,
        overlay: bool,
    ) -> io::Result<Self> {
        let compiler = Compiler::new(source);
        let compiled = if overlay {
            let plan = CompilePlan::new("rabbit")
                .include("weasel")
                .merge("rabbit")
                .patch_optional("weasel.custom", "patch")
                .patch_optional("rabbit.custom", "patch");
            compiler.compile_plan(&plan)
        } else {
            compiler.compile(kind.resource())
        }
        .map_err(io::Error::other)?;
        let mut root = legacy_persisted_tree(&compiled.root).map_err(io::Error::other)?;
        let map = root
            .as_map()
            .ok_or_else(|| io::Error::other("invalid frontend configuration"))?;
        if kind == FrontendKind::Rabbit
            && !rabbit_version_valid(
                root.get("rabbit_config_version").and_then(Node::as_str),
                root.get("config_version").and_then(Node::as_str),
            )
        {
            return Err(io::Error::other(
                "invalid Rabbit frontend configuration version",
            ));
        }
        if overlay {
            let mut map = map.clone();
            map.remove(OVERLAY_FORMAT);
            root = Node::map(map);
        }
        let mut dependencies = compiled.dependencies;
        if dependencies.remove(LEGACY_BASE) {
            dependencies.insert("weasel".into());
        }
        Ok(Self {
            root,
            kind,
            dependencies,
        })
    }

    /// Compile stock separately when settings need to classify an upstream
    /// preset or migrate an old patch; this never publishes a cache.
    pub fn compile_stock(shared: &Path, user: &Path) -> io::Result<Self> {
        Self::compile_source(
            FrontendSource::new(shared, user),
            FrontendKind::Weasel,
            false,
        )
    }

    /// Recover the last valid active cache after compilation fails. An orphaned
    /// Rabbit cache must not enable extensions.
    pub fn load_legacy(shared: &Path, user: &Path) -> io::Result<Self> {
        let read = |kind: FrontendKind| -> io::Result<Self> {
            let text =
                fs::read_to_string(user.join("build").join(format!("{}.yaml", kind.resource())))?;
            let config = parse_yaml(&text).map_err(io::Error::other)?;
            let mut map = config
                .as_map()
                .ok_or_else(|| io::Error::other("invalid cached frontend configuration"))?
                .clone();
            map.remove("__build_info");
            let root = Node::map(map);
            if kind == FrontendKind::Rabbit
                && !rabbit_version_valid(
                    root.get("rabbit_config_version").and_then(Node::as_str),
                    root.get("config_version").and_then(Node::as_str),
                )
            {
                return Err(io::Error::other(
                    "invalid cached Rabbit frontend configuration",
                ));
            }
            Ok(Self {
                root,
                kind,
                dependencies: BTreeSet::new(),
            })
        };
        if crate::frontend_deploy::rabbit_source_available(shared, user)
            && let Ok(rabbit) = read(FrontendKind::Rabbit)
        {
            return Ok(rabbit);
        }
        Self::compile_stock(shared, user).or_else(|_| read(FrontendKind::Weasel))
    }

    /// Atomically publish only the active frontend cache. Leave an existing
    /// inactive cache untouched; the upstream installer owns its deployment.
    pub fn publish(&self, user: &Path) -> io::Result<()> {
        let text = emit_yaml(&self.root).map_err(io::Error::other)?;
        let build = user.join("build");
        fs::create_dir_all(&build)?;
        let path = build.join(format!("{}.yaml", self.kind.resource()));
        if fs::read_to_string(&path).is_ok_and(|previous| previous == text) {
            return Ok(());
        }
        let mut temporary = tempfile::NamedTempFile::new_in(&build)?;
        temporary.write_all(text.as_bytes())?;
        temporary.as_file().sync_all()?;
        temporary.persist(path).map_err(|e| e.error)?;
        Ok(())
    }

    pub fn rabbit(&self) -> Option<&Node> {
        (self.kind == FrontendKind::Rabbit).then_some(&self.root)
    }
    pub fn effective(&self) -> &Node {
        &self.root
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
            config.effective().get("style/x").and_then(Node::as_str),
            Some("user")
        );
        assert_eq!(
            config.effective().get("style/y").and_then(Node::as_str),
            Some("custom")
        );
        assert_eq!(
            config.effective().get("style/z").and_then(Node::as_str),
            Some("rabbit-custom")
        );
        assert!(!user.join("build").exists());
        assert!(config.dependencies().contains("weasel"));
        assert!(!config.dependencies().contains(LEGACY_BASE));
        fs::remove_file(shared.join("rabbit.yaml")).unwrap();
        let stock = FrontendSnapshot::compile(&shared, &user).unwrap();
        assert!(stock.rabbit().is_none());
        assert!(stock.dependencies().contains("rabbit"));
        assert_eq!(
            stock.effective().get("style/y").and_then(Node::as_str),
            Some("custom")
        );
    }
    #[test]
    fn overlay_compiles_once_and_preserves_inactive_cache() {
        let root = tempfile::tempdir().unwrap();
        let shared = root.path().join("shared");
        let user = root.path().join("user");
        fs::create_dir(&shared).unwrap();
        fs::create_dir(&user).unwrap();
        fs::write(
            shared.join("weasel.yaml"),
            "config_version: 1\nitems: [base]\nstyle: {x: stock, y: stock}\n",
        )
        .unwrap();
        let defaults = "rabbit_config_version: 1\nstyle: {y: rabbit}\n";
        fs::write(shared.join("rabbit.yaml"), format!("__include: {LEGACY_BASE}:/\n{defaults}__patch: [weasel.custom:/patch?, rabbit.custom:/patch?]\n")).unwrap();
        fs::write(
            user.join("weasel.custom.yaml"),
            "patch: {items/@next: stock, style/x: patched}\n",
        )
        .unwrap();
        fs::write(
            user.join("rabbit.custom.yaml"),
            "patch: {items/@next: rabbit}\n",
        )
        .unwrap();
        let legacy = FrontendSnapshot::compile(&shared, &user).unwrap();
        fs::write(
            shared.join("rabbit.yaml"),
            format!("{OVERLAY_FORMAT}: overlay\n{defaults}"),
        )
        .unwrap();
        let snapshot = FrontendSnapshot::compile(&shared, &user).unwrap();
        assert_eq!(legacy.effective(), snapshot.effective());
        assert_eq!(
            snapshot.effective().get("items"),
            Some(&Node::list(vec![
                Node::scalar("base"),
                Node::scalar("stock"),
                Node::scalar("rabbit"),
            ]))
        );
        assert!(snapshot.dependencies().contains("rabbit"));
        assert!(snapshot.dependencies().contains("weasel"));
        assert_eq!(
            snapshot.dependencies(),
            &["weasel", "rabbit", "weasel.custom", "rabbit.custom"]
                .into_iter()
                .map(str::to_owned)
                .collect::<BTreeSet<_>>()
        );
        snapshot.publish(&user).unwrap();
        let rabbit_cache = user.join("build/rabbit.yaml");
        let stock_cache = user.join("build/weasel.yaml");
        assert!(rabbit_cache.is_file());
        assert!(!stock_cache.exists());
        let saved_rabbit = fs::read(&rabbit_cache).unwrap();
        fs::write(&stock_cache, "upstream cache").unwrap();
        snapshot.publish(&user).unwrap();
        assert_eq!(fs::read_to_string(&stock_cache).unwrap(), "upstream cache");
        assert_eq!(
            FrontendSnapshot::load_legacy(&shared, &user)
                .unwrap()
                .effective(),
            snapshot.effective()
        );

        // Removing Rabbit disables extensions even with its cache still present.
        fs::remove_file(shared.join("rabbit.yaml")).unwrap();
        let stock = FrontendSnapshot::compile(&shared, &user).unwrap();
        assert!(stock.rabbit().is_none());
        assert!(
            FrontendSnapshot::load_legacy(&shared, &user)
                .unwrap()
                .rabbit()
                .is_none()
        );
        stock.publish(&user).unwrap();
        assert_eq!(
            parse_yaml(&fs::read_to_string(stock_cache).unwrap()).unwrap(),
            *stock.effective()
        );
        assert_eq!(fs::read(rabbit_cache).unwrap(), saved_rabbit);
    }

    #[test]
    fn legacy_standalone_and_invalid_overlay_do_not_change_meaning() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        fs::write(
            dir.join("weasel.yaml"),
            "config_version: 1\nstock_only: true\n",
        )
        .unwrap();
        fs::write(
            dir.join("rabbit.yaml"),
            "config_version: 2\nrabbit_config_version: 1\nstandalone: true\n",
        )
        .unwrap();
        let standalone = FrontendSnapshot::compile(dir, dir).unwrap();
        assert!(standalone.rabbit().is_some());
        assert!(standalone.effective().get("stock_only").is_none());
        standalone.publish(dir).unwrap();
        for invalid in [
            "rabbit_defaults_format: unknown\nrabbit_config_version: 1\n",
            "rabbit_defaults_format: overlay\nrabbit_config_version: 1\n__patch: {standalone: false}\n",
        ] {
            fs::write(dir.join("rabbit.yaml"), invalid).unwrap();
            assert!(FrontendSnapshot::compile(dir, dir).is_err());
            assert_eq!(
                FrontendSnapshot::load_legacy(dir, dir).unwrap().effective(),
                standalone.effective()
            );
        }
    }
}
