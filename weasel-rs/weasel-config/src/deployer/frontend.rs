//! Standalone front-end configuration compilation and source-preserving edits.
mod edit;

use super::profile::Profile;
use crate::config::{Error, Result};
use crate::frontend_snapshot::{FrontendSnapshot, Node};
use edit::Patch;
use std::{fs, io, io::Write, path::Path};

pub(crate) struct SettingsView {
    snapshot: FrontendSnapshot,
}
impl SettingsView {
    pub(crate) fn rabbit_available(&self) -> bool {
        self.snapshot.rabbit().is_some()
    }
    pub(crate) fn root(&self) -> &Node {
        self.snapshot.effective()
    }
    pub(crate) fn string(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .root()
            .get(key)
            .and_then(Node::as_str)
            .map(str::to_owned))
    }
    pub(crate) fn map_keys(&self, key: &str) -> Result<Vec<String>> {
        Ok(self
            .root()
            .get(key)
            .and_then(Node::as_map)
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default())
    }
}

pub(crate) fn effective_settings(profile: &Profile) -> Result<SettingsView> {
    let paths = profile.settings()?;
    let snapshot = FrontendSnapshot::compile(
        Path::new(paths.shared_data_dir),
        Path::new(paths.user_data_dir),
    )?;
    Ok(SettingsView { snapshot })
}

/// Full deployment may migrate legacy extension-only literal keys, but no
/// native compiler or Levers API is required for the frontend.
pub(crate) fn deploy(profile: &Profile) -> Result<bool> {
    let paths = profile.settings()?;
    let shared = Path::new(paths.shared_data_dir);
    let user = Path::new(paths.user_data_dir);
    let snapshot = FrontendSnapshot::compile(shared, user)?;
    let snapshot = if snapshot.rabbit().is_some() {
        migrate_extensions(shared, user, snapshot)?
    } else {
        snapshot
    };
    snapshot.publish(user)?;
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

/// Migrate only literal patch keys emitted by older configuration tools.
/// Preserve comments/unknown directives and retain the exact original backup.
fn migrate_extensions(
    shared: &Path,
    user: &Path,
    snapshot: FrontendSnapshot,
) -> Result<FrontendSnapshot> {
    // Unsupported manual patch expressions remain valid compiler input but
    // must not be silently rewritten by the settings tool.
    let Ok(mut stock) = Patch::load(shared, user, "weasel.custom") else {
        return Ok(snapshot);
    };
    if stock.original().is_none() {
        return Ok(snapshot);
    }
    let Ok(keys) = stock.keys() else {
        return Ok(snapshot);
    };
    // Only migration needs the independently compiled stock view; the
    // running frontend keeps just the effective Rabbit configuration.
    if !keys
        .iter()
        .any(|key| is_extension(key, "") || preset_id(key).is_some())
    {
        return Ok(snapshot);
    }
    let stock_snapshot = FrontendSnapshot::compile_stock(shared, user)?;
    let mut legacy = Vec::new();
    for key in &keys {
        if keys.iter().any(|other| overlaps_manual_key(other, key)) {
            continue;
        }
        if let Some(value) = stock_snapshot.effective().get(key).and_then(Node::as_str)
            && is_extension(key, value)
        {
            legacy.push((key.clone(), value.to_owned()));
        }
    }
    if legacy.is_empty() {
        return Ok(snapshot);
    }
    let Ok(mut rabbit) = Patch::load(shared, user, "rabbit.custom") else {
        return Ok(snapshot);
    };
    let Ok(existing) = rabbit.keys() else {
        return Ok(snapshot);
    };
    legacy.retain(|(key, _)| !existing.iter().any(|other| overlaps_manual_key(other, key)));
    if legacy.is_empty() {
        return Ok(snapshot);
    }
    for (key, value) in &legacy {
        if !existing.contains(key) {
            rabbit.set(key, value)?;
        }
        stock.remove(key)?;
    }
    let backup = user.join("build/.rabbit/weasel.custom.before-migration.yaml");
    let directory = backup.parent().expect("backup has a parent");
    fs::create_dir_all(directory)?;
    if !backup.try_exists()? {
        let mut temp = tempfile::NamedTempFile::new_in(directory)?;
        temp.write_all(stock.original().unwrap_or_default().as_bytes())?;
        temp.as_file().sync_all()?;
        temp.persist_noclobber(&backup).map_err(|e| e.error)?;
    }
    Ok(edit::commit(shared, user, &stock, Some(&rabbit), |_| {
        Ok(())
    })?)
}

/// Route standard values to the stock patch; only Rabbit extensions or
/// Rabbit-specific presets go to its own patch. No native settings runtime.
pub(crate) fn write_changes(profile: &Profile, changes: &[(String, String)]) -> Result<()> {
    if changes.is_empty() {
        return Ok(());
    }
    let paths = profile.settings()?;
    let shared = Path::new(paths.shared_data_dir);
    let user = Path::new(paths.user_data_dir);
    let snapshot = FrontendSnapshot::compile(shared, user)?;
    let mut stock = Patch::load(shared, user, "weasel.custom")?;
    let mut rabbit = snapshot
        .rabbit()
        .map(|_| Patch::load(shared, user, "rabbit.custom"))
        .transpose()?;
    if rabbit.is_none() && changes.iter().any(|(key, value)| is_extension(key, value)) {
        return Err(Error::RabbitUnavailable);
    }
    // Only preset routing needs to distinguish upstream from Rabbit defaults.
    let stock_snapshot = if rabbit.is_some()
        && changes.iter().any(|(key, _)| {
            preset_id(key).is_some()
                || matches!(
                    key.as_str(),
                    "style/color_scheme" | "style/color_scheme_dark"
                )
        }) {
        Some(FrontendSnapshot::compile_stock(shared, user)?)
    } else {
        None
    };
    let stock_presets = stock_snapshot
        .as_ref()
        .and_then(|stock| stock.effective().get("preset_color_schemes"))
        .and_then(Node::as_map);
    let is_stock_preset = |id: &str| stock_presets.is_some_and(|m| m.contains_key(id));
    for (key, value) in changes {
        let rabbit_only = rabbit.is_some()
            && (is_extension(key, value)
                || preset_id(key).is_some_and(|id| !is_stock_preset(id))
                || (matches!(
                    key.as_str(),
                    "style/color_scheme" | "style/color_scheme_dark"
                ) && !is_stock_preset(value)));
        if rabbit_only {
            rabbit.as_mut().expect("Rabbit present").set(key, value)?;
        } else {
            if let Some(rabbit) = &mut rabbit {
                if rabbit
                    .keys()?
                    .iter()
                    .any(|other| overlaps_manual_key(other, key))
                {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "manual Rabbit patch overlaps this setting; edit manually",
                    )
                    .into());
                }
                rabbit.remove(key)?;
            }
            stock.set(key, value)?;
        }
    }
    let snapshot = edit::commit(shared, user, &stock, rabbit.as_ref(), |snapshot| {
        for (key, value) in changes {
            if snapshot.effective().get(key).and_then(Node::as_str) != Some(value.as_str()) {
                return Err(io::Error::other(format!(
                    "frontend edit did not apply: {key}"
                )));
            }
        }
        Ok(())
    })?;
    snapshot.publish(user)?;
    Ok(())
}
