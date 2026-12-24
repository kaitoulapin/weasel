//! Deploy independent frontend configurations through librime's own compiler.
use std::{
    collections::HashSet,
    fs, io,
    io::Write,
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use rime_api::Deployer;

use super::profile::Profile;
use crate::config::{Error, Result};

const GENERATOR: &str = "Weasel::Config";
const BASE: &str = "build/.rabbit/weasel-base.custom.yaml";

/// Keep the source resource separate from any automatically applied user patch.
/// Its .custom suffix deliberately disables librime's automatic patch plugin.
fn prepare_base(profile: &Profile) -> Result<()> {
    let settings = profile.settings()?;
    let user = Path::new(settings.user_data_dir);
    let shared = Path::new(settings.shared_data_dir);
    let bytes = match fs::read(user.join("weasel.yaml")) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            fs::read(shared.join("weasel.yaml"))?
        }
        Err(error) => return Err(error.into()),
    };
    let target = user.join(BASE);
    match fs::read(&target) {
        Ok(previous) if previous == bytes => return Ok(()),
        Ok(_) => {
            // Rime stores dependency timestamps in whole seconds.
            let previous = fs::metadata(&target)?
                .modified()?
                .duration_since(UNIX_EPOCH)?;
            let now = SystemTime::now().duration_since(UNIX_EPOCH)?;
            if previous.as_secs() == now.as_secs() {
                std::thread::sleep(
                    Duration::from_secs(1) - Duration::from_nanos(u64::from(now.subsec_nanos()))
                        + Duration::from_millis(20),
                );
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let directory = target.parent().expect("base resource has a parent");
    fs::create_dir_all(directory)?;
    let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
    temporary.write_all(&bytes)?;
    temporary.as_file().sync_all()?;
    temporary.persist(&target).map_err(|error| error.error)?;
    Ok(())
}

pub(crate) fn deploy(runtime: &mut Deployer, profile: &Profile) -> Result<bool> {
    // Run the standard task first so legacy, obsolete user copies are handled
    // exactly as upstream would handle them before we snapshot the raw source.
    if !runtime.deploy_config_file("weasel.yaml", "config_version")? {
        return Ok(false);
    }
    if migrate_extensions(runtime, profile)?
        && !runtime.deploy_config_file("weasel.yaml", "config_version")?
    {
        return Ok(false);
    }
    prepare_base(profile)?;
    if !runtime.deploy_config_file("rabbit.yaml", "config_version")? {
        return Ok(false);
    }
    let generated = Path::new(profile.settings()?.user_data_dir).join("build/rabbit.yaml");
    let compiled = runtime.user_settings("rabbit", GENERATOR)?;
    if !generated.is_file()
        || compiled.string("rabbit_config_version")?.as_deref() != Some("1")
        || compiled.string("config_version")?.is_none()
    {
        return Err(Error::DeploymentNotApplied {
            patch: "rabbit.yaml",
        });
    }
    Ok(true)
}

fn preset_id(key: &str) -> Option<&str> {
    let (id, field) = key.strip_prefix("preset_color_schemes/")?.split_once('/')?;
    crate::theme::color_keys()
        .any(|candidate| candidate == field)
        .then_some(id)
}

fn overlaps_manual_key(other: &str, key: &str) -> bool {
    if other == key {
        return false;
    }
    let path = other
        .strip_suffix("/+")
        .or_else(|| other.strip_suffix("/="))
        .unwrap_or(other);
    path.is_empty()
        || path == key
        || key
            .strip_prefix(path)
            .is_some_and(|rest| rest.starts_with('/'))
        || path
            .strip_prefix(key)
            .is_some_and(|rest| rest.starts_with('/'))
}

fn is_extension(key: &str, value: &str) -> bool {
    crate::style::style_fields().any(|field| field.key == key && field.rabbit_extension())
        || (preset_id(key).is_some() && crate::theme::SYSTEM_COLORS.contains(&value))
}

/// Migrate only literal patch keys emitted by our previous configuration tool.
/// Never infer ownership from a nested or arbitrary Rime patch expression.
fn migrate_extensions(runtime: &mut Deployer, profile: &Profile) -> Result<bool> {
    let mut legacy = {
        let settings = runtime.user_settings("weasel", GENERATOR)?;
        let mut legacy = Vec::new();
        let keys = settings.customization_keys()?;
        for key in &keys {
            if keys.iter().any(|other| overlaps_manual_key(other, key)) {
                continue;
            }
            if let Some(value) = settings.string(key)?
                && is_extension(key, &value)
            {
                legacy.push((key.clone(), value));
            }
        }
        legacy
    };
    if legacy.is_empty() {
        return Ok(false);
    }
    // Retain once the original customization (including comments) before the
    // first migration; subsequent deployments do not overwrite the backup.
    let paths = profile.settings()?;
    let user = Path::new(paths.user_data_dir);
    let backup = user.join("build/.rabbit/weasel.custom.before-migration.yaml");
    let directory = backup.parent().expect("backup has a parent");
    fs::create_dir_all(directory)?;
    if !backup.try_exists()? {
        let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
        temporary.write_all(&fs::read(user.join("weasel.custom.yaml"))?)?;
        temporary.as_file().sync_all()?;
        temporary
            .persist_noclobber(&backup)
            .map_err(|error| error.error)?;
    }
    {
        let mut settings = runtime.user_settings("rabbit", GENERATOR)?;
        let existing = settings
            .customization_keys()?
            .into_iter()
            .collect::<HashSet<_>>();
        let mut changed = false;
        legacy.retain(|(key, _)| !existing.iter().any(|other| overlaps_manual_key(other, key)));
        if legacy.is_empty() {
            return Ok(false);
        }
        for (key, value) in &legacy {
            // The newer explicit customization always wins.
            if !existing.contains(key) {
                settings.set_string(key, value)?;
                changed = true;
            }
        }
        if changed {
            settings.save()?;
        }
        let saved = settings.customization_keys()?;
        if legacy.iter().any(|(key, _)| !saved.contains(key)) {
            return Err(Error::DeploymentNotApplied {
                patch: "rabbit.custom.yaml",
            });
        }
    }
    // Only remove the old values after their destination was persisted.
    let mut settings = runtime.user_settings("weasel", GENERATOR)?;
    for (key, _) in &legacy {
        settings.remove_customization(key)?;
    }
    settings.save()?;
    Ok(true)
}

/// Save compatible values to upstream and extension-only values to Rabbit.
/// A literal color in Weasel is deliberately retained as a downgrade fallback.
pub(crate) fn write_changes(runtime: &mut Deployer, changes: &[(String, String)]) -> Result<()> {
    let stock_presets = {
        let stock = runtime.user_settings("weasel", GENERATOR)?;
        stock
            .map_keys("preset_color_schemes")?
            .into_iter()
            .collect::<HashSet<_>>()
    };
    let rabbit_keys = {
        let rabbit = runtime.user_settings("rabbit", GENERATOR)?;
        rabbit
            .customization_keys()?
            .into_iter()
            .collect::<HashSet<_>>()
    };
    let (rabbit, stock): (Vec<_>, Vec<_>) = changes.iter().partition(|(key, value)| {
        is_extension(key, value)
            || preset_id(key).is_some_and(|id| !stock_presets.contains(id))
            || (matches!(
                key.as_str(),
                "style/color_scheme" | "style/color_scheme_dark"
            ) && !stock_presets.contains(value))
    });
    if stock.iter().any(|(key, _)| {
        rabbit_keys
            .iter()
            .any(|other| overlaps_manual_key(other, key))
    }) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a manual Rabbit patch overlaps this setting; edit that patch directly",
        )
        .into());
    }
    if !stock.is_empty() {
        let mut settings = runtime.user_settings("weasel", GENERATOR)?;
        for (key, value) in &stock {
            settings.set_string(key, value)?;
        }
        settings.save()?;
    }
    let remove = stock
        .into_iter()
        .filter(|(key, _)| rabbit_keys.contains(key))
        .collect::<Vec<_>>();
    if !rabbit.is_empty() || !remove.is_empty() {
        let mut settings = runtime.user_settings("rabbit", GENERATOR)?;
        for (key, value) in rabbit {
            settings.set_string(key, value)?;
        }
        for (key, _) in remove {
            settings.remove_customization(key)?;
        }
        settings.save()?;
    }
    Ok(())
}
