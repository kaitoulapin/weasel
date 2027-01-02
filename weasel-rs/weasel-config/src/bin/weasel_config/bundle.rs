//! Release-owned shared data cleanup. The new package inventory and the
//! previous installation inventory are separate files, so overlaying a ZIP
//! or running Inno Setup cannot erase the previous ownership record.
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, Read, Write},
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
};
use weasel_platform::setup::{OwnedFileOutcome, remove_empty_owned_directory, remove_owned_file};

const HEADER: &str = "rabbit-bundle-v1";
const METADATA: &str = "metadata";
const CURRENT: &str = "metadata/rabbit-bundle.manifest";
const INSTALLED: &str = "metadata/.rabbit-bundle-installed.manifest";
const OLD_CURRENT: &str = "rabbit-bundle.manifest";
const OLD_INSTALLED: &str = ".rabbit-bundle-installed.manifest";
const OLD_UPDATE: &str = "rabbit-update.txt";
const LEGACY: &str = include_str!("../../../../../resource/rime/legacy-bundle.manifest");
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
const REPARSE_POINT: u32 = 0x400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    Prune,
    Retire,
    Uninstall,
}

#[derive(Clone, Debug)]
struct Entry {
    name: String,
    hashes: BTreeSet<String>,
}

#[derive(Clone, Debug, Default)]
struct Manifest(BTreeMap<String, Entry>);

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn valid_name(name: &str) -> bool {
    // No absolute paths, path traversal, alternate data streams, UNC, or
    // user-directory paths. Only specific release-owned files are managed outside data/.
    (name.starts_with("data/")
        || name == "docs/COPYING-rime-ice.txt"
        || name == "README.txt"
        || name == "LICENSE.txt"
        || name == "weasel-renderer.exe"
        || name == "rime-install.exe"
        || name == "docs/COPYING-plum-rs.txt"
        || name == "COPYING-plum-rs.txt")
        && name.split('/').all(|part| {
            !part.is_empty()
                && part != "."
                && part != ".."
                && !part.ends_with('.')
                && part
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        })
}

impl Manifest {
    fn parse(text: &str) -> io::Result<Self> {
        let mut lines = text.lines();
        if lines.next() != Some(HEADER) {
            return Err(invalid("invalid Rabbit bundle manifest header"));
        }
        let mut result = Self::default();
        for line in lines {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (hash, name) = line
                .split_once('\t')
                .ok_or_else(|| invalid("invalid bundle record"))?;
            if hash.len() != 64 || !hash.bytes().all(|c| c.is_ascii_hexdigit()) || !valid_name(name)
            {
                return Err(invalid(format!("invalid bundle path or SHA256: {name:?}")));
            }
            let entry = result
                .0
                .entry(name.to_ascii_lowercase())
                .or_insert_with(|| Entry {
                    name: name.into(),
                    hashes: BTreeSet::new(),
                });
            if entry.name != name {
                return Err(invalid("bundle contains ambiguous Windows path casing"));
            }
            entry.hashes.insert(hash.to_ascii_lowercase());
        }
        Ok(result)
    }

    fn merge(&mut self, other: Self) {
        for (key, value) in other.0 {
            self.0
                .entry(key)
                .and_modify(|entry| entry.hashes.extend(value.hashes.iter().cloned()))
                .or_insert(value);
        }
    }

    fn validate_current(&self) -> io::Result<()> {
        if self.0.values().any(|entry| entry.hashes.len() != 1)
            || !["data/default.yaml", "data/weasel.yaml", "data/rabbit.yaml"]
                .iter()
                .all(|key| self.0.contains_key(*key))
        {
            return Err(invalid("incomplete or ambiguous current bundle manifest"));
        }
        Ok(())
    }

    fn read(root: &Path, name: &str) -> io::Result<Option<Self>> {
        let path = root.join(name);
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        if !metadata.is_file()
            || metadata.file_attributes() & REPARSE_POINT != 0
            || metadata.len() > MAX_MANIFEST_BYTES
        {
            return Err(invalid(format!("unsafe bundle inventory: {name}")));
        }
        let mut text = String::new();
        File::open(path)?
            .take(MAX_MANIFEST_BYTES + 1)
            .read_to_string(&mut text)?;
        if text.len() as u64 > MAX_MANIFEST_BYTES {
            return Err(invalid("bundle inventory exceeds size limit"));
        }
        Ok(Some(Self::parse(&text)?))
    }

    fn save(&self, root: &Path) -> io::Result<()> {
        let dir = metadata_dir(root, true)?;
        let mut temporary = tempfile::NamedTempFile::new_in(dir)?;
        writeln!(temporary, "{HEADER}")?;
        for entry in self.0.values() {
            for hash in &entry.hashes {
                writeln!(temporary, "{hash}\t{}", entry.name)?;
            }
        }
        temporary.as_file().sync_all()?;
        temporary
            .persist(root.join(INSTALLED))
            .map_err(|error| error.error)?;
        Ok(())
    }
}

fn metadata_dir(root: &Path, create: bool) -> io::Result<PathBuf> {
    let dir = root.join(METADATA);
    if create {
        match fs::create_dir(&dir) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    match fs::symlink_metadata(&dir) {
        Ok(metadata) if metadata.is_dir() && metadata.file_attributes() & REPARSE_POINT == 0 => {}
        Ok(_) => return Err(invalid("unsafe bundle metadata directory")),
        Err(error) if !create && error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    Ok(dir)
}

fn digest_hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    for byte in bytes {
        text.push(char::from(DIGITS[(byte >> 4) as usize]));
        text.push(char::from(DIGITS[(byte & 15) as usize]));
    }
    text
}

fn file_hash(file: &mut File) -> io::Result<String> {
    let mut hash = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    Ok(digest_hex(&hash.finalize()))
}

fn within(path: &Path, parent: &Path) -> bool {
    let mut actual = path.components();
    parent.components().all(|part| {
        actual.next().is_some_and(|candidate| {
            candidate == part
                || candidate
                    .as_os_str()
                    .to_str()
                    .zip(part.as_os_str().to_str())
                    .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
        })
    })
}

fn protect_user_dir(root: &Path, user: &Path) -> io::Result<()> {
    let user = match user.canonicalize() {
        Ok(user) => user,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    for child in ["data", "docs", METADATA] {
        let managed = root.join(child);
        if within(&user, &managed) || within(&managed, &user) {
            return Err(invalid(
                "configured user data overlaps managed installation resources; refusing cleanup",
            ));
        }
    }
    Ok(())
}

#[derive(Default, Debug, PartialEq, Eq)]
struct Report {
    removed: usize,
    preserved: usize,
}

fn reconcile(root: &Path, user: &Path, mode: Mode, legacy: Manifest) -> io::Result<Report> {
    let root = root.canonicalize()?;
    protect_user_dir(&root, user)?;
    let _ = metadata_dir(&root, false)?;
    let current = Manifest::read(&root, CURRENT)?;
    let new_layout = current.is_some();
    let current = if new_layout {
        current
    } else {
        Manifest::read(&root, OLD_CURRENT)?
    };
    let previous = match Manifest::read(&root, INSTALLED)? {
        Some(previous) => Some(previous),
        None => Manifest::read(&root, OLD_INSTALLED)?,
    };
    if current.is_none() && previous.is_none() && mode != Mode::Prune {
        // Old or incomplete portable copy: unregistering can proceed, but
        // without an ownership anchor no files are touched.
        return Ok(Report::default());
    }
    if mode == Mode::Retire && current.is_none() {
        return Ok(Report::default());
    }
    if mode == Mode::Prune && current.is_none() {
        return Err(invalid("current Rabbit bundle inventory is missing"));
    }
    if let Some(current) = &current {
        current.validate_current()?;
    }
    let current = current.unwrap_or_default();
    if mode == Mode::Prune {
        for entry in current.0.values() {
            let relative: PathBuf = entry.name.split('/').collect();
            let metadata = fs::symlink_metadata(root.join(relative))?;
            if !metadata.is_file() || metadata.file_attributes() & REPARSE_POINT != 0 {
                return Err(invalid(format!(
                    "missing or unsafe current bundle resource: {}",
                    entry.name
                )));
            }
        }
    }
    let mut known = legacy;
    known.merge(previous.unwrap_or_default());
    if mode == Mode::Uninstall {
        known.merge(current.clone());
    }
    let mut retained = current.clone();
    let mut report = Report::default();
    let mut empty_candidates = BTreeSet::new();
    for (key, entry) in known.0 {
        if mode != Mode::Uninstall && current.0.contains_key(&key) {
            continue;
        }
        // PathBuf is assembled from validated portable path segments.
        let path: PathBuf = entry.name.split('/').collect();
        for parent in path
            .ancestors()
            .skip(1)
            .filter(|p| p.components().count() > 1)
        {
            empty_candidates.insert(parent.to_owned());
        }
        match remove_owned_file(&root, &path, |file| {
            Ok(entry.hashes.contains(&file_hash(file)?))
        })? {
            OwnedFileOutcome::Missing => {}
            OwnedFileOutcome::Removed => {
                println!("Removed retired bundle resource: {}", entry.name);
                report.removed += 1;
            }
            OwnedFileOutcome::Preserved => {
                println!(
                    "Preserved modified or unsafe bundle resource: {}",
                    entry.name
                );
                report.preserved += 1;
                if mode != Mode::Uninstall {
                    retained.0.insert(key, entry);
                }
            }
        }
    }
    // Only try directories that actually belonged to obsolete resource paths.
    // Deepest-first, no recursion; nonempty and reparse-point directories stay.
    let mut directories: Vec<_> = empty_candidates.into_iter().collect();
    directories.sort_by_key(|p| std::cmp::Reverse(p.components().count()));
    for path in directories {
        if let Err(error) = remove_empty_owned_directory(&root, &path) {
            println!("Preserved bundle directory {}: {error}", path.display());
        }
    }
    if mode == Mode::Uninstall {
        // This marker is owned by the setup helper, never by the user profile.
        for name in [INSTALLED, OLD_INSTALLED] {
            remove_owned_file(&root, Path::new(name), |_| Ok(true))?;
        }
    } else if mode == Mode::Prune {
        retained.save(&root)?;
        // The old inventory remains available until its replacement is durable.
        // Only retire root-level metadata when the new package supplies it.
        if new_layout {
            for name in [OLD_CURRENT, OLD_INSTALLED, OLD_UPDATE] {
                remove_owned_file(&root, Path::new(name), |_| Ok(true))?;
            }
        }
    }
    Ok(report)
}

pub(super) fn run(root: &Path, mode: Mode) -> super::Result<()> {
    let report = reconcile(
        root,
        &weasel_config::preferences::user_dir()?,
        mode,
        Manifest::parse(LEGACY)?,
    )?;
    println!(
        "Bundle cleanup: {} removed, {} preserved.",
        report.removed, report.preserved
    );
    Ok(())
}

pub(super) fn execute(mode: Mode) -> super::Result<i32> {
    let exe = std::env::current_exe()?;
    let root = exe.parent().ok_or("missing installation root")?;
    run(root, mode)?;
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inventory(entries: &[(&str, &[u8])]) -> Manifest {
        let mut text = format!("{HEADER}\n");
        for (name, bytes) in entries {
            text.push_str(&format!("{}\t{name}\n", digest_hex(&Sha256::digest(bytes))));
        }
        Manifest::parse(&text).unwrap()
    }
    fn stage(root: &Path, entries: &[(&str, &[u8])]) {
        for (name, bytes) in entries {
            let file = root.join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, bytes).unwrap();
        }
        let manifest = inventory(entries);
        manifest.save(root).unwrap();
        fs::rename(root.join(INSTALLED), root.join(CURRENT)).unwrap();
    }
    #[test]
    fn cleans_both_flavors_and_t9_preserving_modified_unknown_and_user_data() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let user = root.join("userdata");
        fs::create_dir_all(&user).unwrap();
        fs::write(user.join("weasel.custom.yaml"), b"keep").unwrap();
        let base: [(&str, &[u8]); 3] = [
            ("data/default.yaml", b"default"),
            ("data/weasel.yaml", b"weasel"),
            ("data/rabbit.yaml", b"rabbit"),
        ];
        let mut origin = base.to_vec();
        origin.extend([
            ("data/origin.yaml", b"origin" as &[u8]),
            ("data/modified.yaml", b"original"),
        ]);
        let mut ice = base.to_vec();
        ice.extend([
            ("data/ice.yaml", b"ice" as &[u8]),
            ("docs/COPYING-rime-ice.txt", b"license"),
            ("weasel-renderer.exe", b"experimental renderer"),
        ]);
        let legacy = inventory(&[
            ("data/t9.schema.yaml", b"old t9"),
            ("data/lua/t9_preedit.lua", b"old lua"),
        ]);
        stage(root, &origin);
        reconcile(root, &user, Mode::Prune, legacy.clone()).unwrap();
        let marker = fs::read(root.join(INSTALLED)).unwrap();
        fs::write(root.join("data/modified.yaml"), b"user edit").unwrap();
        fs::write(root.join("data/unowned.yaml"), b"unknown").unwrap();
        fs::write(root.join("data/t9.schema.yaml"), b"old t9").unwrap();
        fs::create_dir_all(root.join("data/lua")).unwrap();
        fs::write(root.join("data/lua/t9_preedit.lua"), b"old lua").unwrap();
        stage(root, &ice);
        fs::write(root.join(INSTALLED), marker).unwrap();
        let r = reconcile(root, &user, Mode::Prune, legacy.clone()).unwrap();
        assert_eq!(
            r,
            Report {
                removed: 3,
                preserved: 1
            }
        );
        assert!(!root.join("data/origin.yaml").exists());
        assert!(!root.join("data/lua").exists());
        assert_eq!(
            fs::read(root.join("data/modified.yaml")).unwrap(),
            b"user edit"
        );
        let marker = fs::read(root.join(INSTALLED)).unwrap();
        // The next package no longer includes either the edited old file or Ice.
        origin.retain(|(name, _)| *name != "data/modified.yaml");
        stage(root, &origin);
        fs::write(root.join(INSTALLED), marker).unwrap();
        let r = reconcile(root, &user, Mode::Prune, legacy.clone()).unwrap();
        assert_eq!(r.removed, 3);
        assert!(!root.join("docs/COPYING-rime-ice.txt").exists());
        assert!(!root.join("weasel-renderer.exe").exists());
        reconcile(root, &user, Mode::Retire, legacy.clone()).unwrap();
        assert!(root.join("data/origin.yaml").exists()); // portable unregister keeps active payload
        reconcile(root, &user, Mode::Uninstall, legacy).unwrap();
        assert!(!root.join("data/origin.yaml").exists());
        assert!(!root.join("data/lua").exists());
        assert_eq!(
            fs::read(root.join("data/modified.yaml")).unwrap(),
            b"user edit"
        );
        assert_eq!(
            fs::read(root.join("data/unowned.yaml")).unwrap(),
            b"unknown"
        );
        assert_eq!(fs::read(user.join("weasel.custom.yaml")).unwrap(), b"keep");
    }

    #[test]
    fn migrates_legacy_root_inventory_and_only_removes_known_docs() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let user = root.join("userdata");
        fs::create_dir(&user).unwrap();
        let base = [
            ("data/default.yaml", b"default" as &[u8]),
            ("data/weasel.yaml", b"weasel"),
            ("data/rabbit.yaml", b"rabbit"),
        ];
        let mut old = base.to_vec();
        old.push(("data/obsolete.yaml", b"obsolete"));
        stage(root, &old);
        fs::rename(root.join(CURRENT), root.join(OLD_INSTALLED)).unwrap();
        fs::copy(root.join(OLD_INSTALLED), root.join(OLD_CURRENT)).unwrap();
        fs::write(root.join("data/obsolete.yaml"), b"obsolete").unwrap();
        fs::write(root.join(OLD_UPDATE), b"old update").unwrap();
        fs::write(root.join("LICENSE.txt"), b"known license").unwrap();
        fs::write(root.join("README.txt"), b"modified readme").unwrap();
        stage(root, &base);
        let legacy = inventory(&[
            ("LICENSE.txt", b"known license"),
            ("README.txt", b"original readme"),
        ]);
        reconcile(root, &user, Mode::Prune, legacy).unwrap();
        for name in [
            OLD_INSTALLED,
            OLD_CURRENT,
            OLD_UPDATE,
            "LICENSE.txt",
            "data/obsolete.yaml",
        ] {
            assert!(!root.join(name).exists(), "{name}");
        }
        assert!(root.join(INSTALLED).is_file());
        assert!(root.join(CURRENT).is_file());
        assert_eq!(
            fs::read(root.join("README.txt")).unwrap(),
            b"modified readme"
        );
    }

    #[test]
    fn retires_only_known_bundled_scheme_installer_files() {
        let known = Manifest::parse(LEGACY).unwrap();
        assert_eq!(known.0["rime-install.exe"].hashes.len(), 6);
        for name in ["docs/COPYING-plum-rs.txt", "COPYING-plum-rs.txt"] {
            assert_eq!(known.0[&name.to_ascii_lowercase()].hashes.len(), 1);
        }

        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let user = root.join("userdata");
        fs::create_dir(&user).unwrap();
        fs::create_dir(root.join("docs")).unwrap();
        fs::write(user.join("rime-install.exe"), b"user program").unwrap();
        fs::write(root.join("rime-install.exe"), b"known old CLI").unwrap();
        fs::write(root.join("docs/COPYING-plum-rs.txt"), b"known license").unwrap();
        fs::write(root.join("COPYING-plum-rs.txt"), b"modified license").unwrap();
        let base = [
            ("data/default.yaml", b"default" as &[u8]),
            ("data/weasel.yaml", b"weasel"),
            ("data/rabbit.yaml", b"rabbit"),
        ];
        stage(root, &base);
        let legacy = inventory(&[
            ("rime-install.exe", b"known old CLI"),
            ("docs/COPYING-plum-rs.txt", b"known license"),
            ("COPYING-plum-rs.txt", b"known license"),
        ]);
        let report = reconcile(root, &user, Mode::Prune, legacy).unwrap();
        assert_eq!(report.removed, 2);
        assert_eq!(report.preserved, 1);
        assert!(!root.join("rime-install.exe").exists());
        assert!(!root.join("docs/COPYING-plum-rs.txt").exists());
        assert_eq!(
            fs::read(root.join("COPYING-plum-rs.txt")).unwrap(),
            b"modified license"
        );
        assert_eq!(
            fs::read(user.join("rime-install.exe")).unwrap(),
            b"user program"
        );
        assert!(root.join("data/default.yaml").exists());
    }

    #[test]
    fn rejects_traversal_absolute_streams_and_user_files() {
        for path in [
            "../file",
            "data/../../file",
            "C:/file",
            "data/file:stream",
            "userdata/default.yaml",
            "docs/not-owned.txt",
            "data//file",
            "data/file.",
        ] {
            assert!(
                Manifest::parse(&format!("{HEADER}\n{}\t{path}", "a".repeat(64))).is_err(),
                "{path}"
            );
        }
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("data")).unwrap();
        assert!(
            protect_user_dir(
                &root.path().canonicalize().unwrap(),
                &root.path().join("data")
            )
            .is_err()
        );
        assert!(
            Manifest::parse(LEGACY)
                .unwrap()
                .0
                .contains_key("data/t9.schema.yaml")
        );
    }
}
