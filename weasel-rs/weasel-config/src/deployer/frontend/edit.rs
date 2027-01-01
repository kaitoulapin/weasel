//! Lossless edits of the literal patch entries owned by the settings tool.
//! Compilation of proposed contents happens before either original is replaced.
use super::overlaps_manual_key;
use crate::frontend_snapshot::FrontendSnapshot;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    io::Write,
    path::{Path, PathBuf},
    str::FromStr,
};
use yaml_edit::{Document, Mapping};

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn reject_link(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            Err(invalid("linked customization; edit the original manually"))
        }
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn read(path: &Path) -> io::Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn keys(map: &Mapping) -> io::Result<BTreeSet<String>> {
    let mut keys = BTreeSet::new();
    for (key, _) in map.iter() {
        let key = key
            .as_scalar()
            .ok_or_else(|| invalid("non-scalar patch key; edit manually"))?
            .as_string();
        if !keys.insert(key) {
            return Err(invalid("duplicate patch key; edit manually"));
        }
    }
    Ok(keys)
}

pub(super) struct Patch {
    id: &'static str,
    path: PathBuf,
    original: Option<String>,
    doc: Document,
    changed: bool,
}
impl Patch {
    pub(super) fn load(shared: &Path, user: &Path, id: &'static str) -> io::Result<Self> {
        let path = user.join(format!("{id}.yaml"));
        reject_link(&path)?;
        let original = read(&path)?;
        let bundled = if original.is_none() {
            read(&shared.join(format!("{id}.yaml")))?
        } else {
            None
        };
        let text = original
            .as_deref()
            .or(bundled.as_deref())
            .unwrap_or("patch: {}\n");
        let doc = Document::from_str(text).map_err(io::Error::other)?;
        if doc.to_string() != text {
            return Err(invalid(
                "lossless YAML editor cannot preserve this document; edit manually",
            ));
        }
        if let Some(root) = doc.as_mapping() {
            keys(&root)?;
        }
        Ok(Self {
            id,
            path,
            original,
            doc,
            changed: false,
        })
    }
    pub(super) fn keys(&self) -> io::Result<BTreeSet<String>> {
        match self.doc.as_mapping() {
            Some(root) => {
                if let Some(patch) = root.get_mapping("patch") {
                    keys(&patch)
                } else if root.get("patch").is_some() {
                    let source =
                        rime_config::parse_yaml(&self.doc.to_string()).map_err(io::Error::other)?;
                    if source.get("patch").is_some_and(rime_config::Node::is_null) {
                        Ok(BTreeSet::new())
                    } else {
                        Err(invalid("non-map patch; edit manually"))
                    }
                } else {
                    Ok(BTreeSet::new())
                }
            }
            None => Ok(BTreeSet::new()),
        }
    }
    pub(super) fn set(&mut self, key: &str, value: &str) -> io::Result<()> {
        let keys = self.keys()?;
        if keys.iter().any(|other| overlaps_manual_key(other, key)) {
            return Err(invalid("manual patch overlaps this setting; edit manually"));
        }
        if self.doc.get_mapping("patch").is_none() && !self.doc.set("patch", Mapping::new()) {
            return Err(invalid("non-map customization; edit manually"));
        }
        let patch = self
            .doc
            .get_mapping("patch")
            .ok_or_else(|| invalid("patch is not a map"))?;
        if let Some(old) = patch.get(key) {
            let old = old
                .as_scalar()
                .ok_or_else(|| invalid("non-scalar patch value; edit manually"))?;
            if old.as_string() == value {
                return Ok(());
            }
        }
        patch.set(key, value);
        self.changed = true;
        Ok(())
    }
    pub(super) fn remove(&mut self, key: &str) -> io::Result<()> {
        if self.keys()?.contains(key) {
            let patch = self
                .doc
                .get_mapping("patch")
                .ok_or_else(|| invalid("patch is not a map"))?;
            if patch
                .get(key)
                .and_then(|node| node.as_scalar().map(|s| s.as_string()))
                .is_none()
            {
                return Err(invalid("non-scalar patch value; edit manually"));
            }
            if patch.remove(key).is_none() {
                return Err(invalid("could not remove patch entry"));
            }
            // Retain a valid empty patch mapping for older Rime readers.
            if patch.iter().next().is_none() {
                self.doc.set("patch", Mapping::new_flow());
            }
            self.changed = true;
        }
        Ok(())
    }
    pub(super) fn original(&self) -> Option<&str> {
        self.original.as_deref()
    }
    fn result(&self) -> Option<String> {
        self.changed.then(|| self.doc.to_string())
    }
    fn verify_unchanged(&self) -> io::Result<()> {
        reject_link(&self.path)?;
        if read(&self.path)? != self.original {
            return Err(invalid("customization changed on disk; reopen the editor"));
        }
        Ok(())
    }
}

fn atomic_write(path: &Path, text: &str) -> io::Result<()> {
    let directory = path
        .parent()
        .ok_or_else(|| invalid("invalid customization path"))?;
    let mut temp = tempfile::NamedTempFile::new_in(directory)?;
    temp.write_all(text.as_bytes())?;
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|error| error.error)?;
    Ok(())
}

/// Validate the complete proposed configuration, then replace only changed
/// sources. If a subsequent file write fails, roll back earlier owned writes.
pub(super) fn commit(
    shared: &Path,
    user: &Path,
    stock: &Patch,
    rabbit: Option<&Patch>,
    verify: impl FnOnce(&FrontendSnapshot) -> io::Result<()>,
) -> io::Result<FrontendSnapshot> {
    let patches = std::iter::once(stock).chain(rabbit);
    let mut overrides = BTreeMap::new();
    for patch in patches.clone() {
        patch.verify_unchanged()?;
        if let Some(text) = patch.result() {
            overrides.insert(patch.id.to_owned(), text);
        }
    }
    let snapshot = FrontendSnapshot::compile_staged(shared, user, overrides.clone())?;
    verify(&snapshot)?;
    let mut written: Vec<(&Patch, &str)> = Vec::new();
    for patch in patches {
        let Some(text) = overrides.get(patch.id) else {
            continue;
        };
        if let Err(error) = patch
            .verify_unchanged()
            .and_then(|()| atomic_write(&patch.path, text))
        {
            for (old, saved) in written.into_iter().rev() {
                if read(&old.path)?.as_deref() != Some(saved) {
                    return Err(io::Error::other(format!(
                        "{error}; concurrent edit prevents rollback"
                    )));
                }
                if let Some(original) = &old.original {
                    atomic_write(&old.path, original)?;
                } else {
                    fs::remove_file(&old.path)?;
                }
            }
            return Err(error);
        }
        written.push((patch, text));
    }
    Ok(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_handwritten_comments_and_unrelated_duplicate_directives() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("weasel.custom.yaml");
        let source = "# keep root\npatch:\n  # keep note\n  'style/font_point': 12 # keep inline\n  style/layout:\n    __patch: {margin: 1}\n    __patch: {border: 0}\n";
        fs::write(&file, source).unwrap();
        let mut patch = Patch::load(root.path(), root.path(), "weasel.custom").unwrap();
        patch.set("style/font_point", "18").unwrap();
        let amended = patch.result().unwrap();
        assert!(amended.contains("# keep root"));
        assert!(amended.contains("# keep note"));
        assert!(amended.contains("# keep inline"));
        assert_eq!(amended.matches("__patch:").count(), 2);
        assert_eq!(fs::read_to_string(file).unwrap(), source);
        assert!(patch.set("style/layout/margin", "2").is_err());
    }
    #[test]
    fn staged_validation_failure_leaves_both_sources_byte_identical() {
        let root = tempfile::tempdir().unwrap();
        let shared = root.path().join("shared");
        let user = root.path().join("user");
        fs::create_dir(&shared).unwrap();
        fs::create_dir(&user).unwrap();
        fs::write(
            shared.join("weasel.yaml"),
            "config_version: 1\nstyle: {font_point: 12}\n",
        )
        .unwrap();
        fs::write(shared.join("rabbit.yaml"), "__include: build/.rabbit/weasel-base.custom:/\nrabbit_config_version: 1\n__patch: [weasel.custom:/patch?, rabbit.custom:/patch?]\n").unwrap();
        let original_stock = "# stock\npatch: null\n";
        let original_rabbit = "# rabbit\npatch: {}\n";
        fs::write(user.join("weasel.custom.yaml"), original_stock).unwrap();
        fs::write(user.join("rabbit.custom.yaml"), original_rabbit).unwrap();
        let mut stock = Patch::load(&shared, &user, "weasel.custom").unwrap();
        let mut rabbit = Patch::load(&shared, &user, "rabbit.custom").unwrap();
        stock.set("style/font_point", "25").unwrap();
        rabbit.set("global_schema", "true").unwrap();
        assert!(
            commit(&shared, &user, &stock, Some(&rabbit), |_| Err(invalid(
                "expected failure"
            )))
            .is_err()
        );
        assert_eq!(
            fs::read_to_string(user.join("weasel.custom.yaml")).unwrap(),
            original_stock
        );
        assert_eq!(
            fs::read_to_string(user.join("rabbit.custom.yaml")).unwrap(),
            original_rabbit
        );
        let snapshot = commit(&shared, &user, &stock, Some(&rabbit), |_| Ok(())).unwrap();
        assert_eq!(
            snapshot
                .effective()
                .get("style/font_point")
                .and_then(rime_config::Node::as_i32),
            Some(25)
        );
        assert_eq!(
            snapshot
                .effective()
                .get("global_schema")
                .and_then(rime_config::Node::as_bool),
            Some(true)
        );
    }
}
