//! Deploy independent frontend configurations through librime's own compiler.
use std::{collections::HashSet, fs, io, io::Write, path::Path};

use rime_api::{Deployer, UserSettings};

use super::profile::Profile;
use crate::config::{Error, Result};

const GENERATOR: &str = "Weasel::Config";

/// Select the same frontend as the engine, ignoring orphaned compiled overlays.
pub(crate) fn effective_id(runtime: &mut Deployer, profile: &Profile) -> Result<&'static str> {
    let paths = profile.settings()?;
    let user = Path::new(paths.user_data_dir);
    if crate::frontend_deploy::rabbit_source_available(Path::new(paths.shared_data_dir), user)
        && user.join("build/rabbit.yaml").is_file()
    {
        let settings = runtime.user_settings("rabbit", GENERATOR)?;
        if crate::frontend_deploy::rabbit_version_valid(
            settings.string("rabbit_config_version")?.as_deref(),
            settings.string("config_version")?.as_deref(),
        ) {
            return Ok("rabbit");
        }
    }
    Ok("weasel")
}

pub(crate) fn effective_settings<'a>(
    runtime: &'a mut Deployer,
    profile: &Profile,
) -> Result<UserSettings<'a>> {
    let id = effective_id(runtime, profile)?;
    Ok(runtime.user_settings(id, GENERATOR)?)
}

pub(crate) fn deploy(runtime: &mut Deployer, profile: &Profile) -> Result<bool> {
    // Deploy the stock frontend before preparing the unpatched baseline.
    if !runtime.deploy_config_file("weasel.yaml", "config_version")? {
        return Ok(false);
    }
    let paths = profile.settings()?;
    if !crate::frontend_deploy::rabbit_source_available(
        Path::new(paths.shared_data_dir),
        Path::new(paths.user_data_dir),
    ) {
        return Ok(true);
    }
    if migrate_extensions(runtime, profile)?
        && !runtime.deploy_config_file("weasel.yaml", "config_version")?
    {
        return Ok(false);
    }
    if !crate::frontend_deploy::compile_rabbit(
        Path::new(paths.shared_data_dir),
        Path::new(paths.user_data_dir),
        |file, key| runtime.deploy_config_file(file, key),
    )? {
        return Ok(false);
    }
    let generated = Path::new(paths.user_data_dir).join("build/rabbit.yaml");
    let compiled = runtime.user_settings("rabbit", GENERATOR)?;
    if !generated.is_file()
        || !crate::frontend_deploy::rabbit_version_valid(
            compiled.string("rabbit_config_version")?.as_deref(),
            compiled.string("config_version")?.as_deref(),
        )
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
    key == "global_schema"
        || key == "discard_preedit_on_external_termination"
        || key == weasel_core::render_backend::DISABLE_RENDER_FALLBACK_KEY
        || key == weasel_core::render_backend::INDEPENDENT_RENDERING_KEY
        || key == weasel_core::render_backend::RENDERER_OWNED_PRESENTATION_KEY
        || key == weasel_core::render_backend::RenderBackend::KEY
        || key == weasel_core::render_backend::VelloGpuBackend::KEY
        || key == weasel_core::render_backend::D2dDevicePreference::KEY
        || key == weasel_core::render_backend::RendererPriority::KEY
        || crate::style::style_fields().any(|field| field.key == key && field.rabbit_extension())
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
pub(crate) fn write_changes(
    runtime: &mut Deployer,
    profile: &Profile,
    changes: &[(String, String)],
) -> Result<()> {
    if effective_id(runtime, profile)? == "weasel" {
        // Do not modify inactive Rabbit patches or write incompatible extensions
        // into the upstream customization when Rabbit cannot be applied.
        if changes.iter().any(|(key, value)| is_extension(key, value)) {
            return Err(Error::RabbitUnavailable);
        }
        let mut settings = runtime.user_settings("weasel", GENERATOR)?;
        for (key, value) in changes {
            settings.set_string(key, value)?;
        }
        settings.save()?;
        return Ok(());
    }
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
