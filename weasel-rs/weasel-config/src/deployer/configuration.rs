use rime_api::{Deployer, SchemaSelection};

use std::{
    fs::OpenOptions,
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use super::profile::Profile;
use crate::config::{Error, Result};

/// The deployment scopes for settings edited through Levers.
#[derive(Clone, Copy)]
pub(crate) enum SavedPatch {
    Schemes,
    Frontend,
    RabbitRender,
}

impl SavedPatch {
    fn file(self) -> &'static str {
        match self {
            Self::Schemes => "default.custom.yaml",
            Self::Frontend => "weasel.custom.yaml or rabbit.custom.yaml",
            Self::RabbitRender => "rabbit.custom.yaml",
        }
    }
}

/// A successful native deployment can still reuse stale generated YAML: Rime
/// stores dependency timestamps in whole seconds. Only refresh the saved
/// patch's modification time when verification actually detects stale output.
/// Never repeat a failed native deployment or overwrite the saved contents.
pub(crate) fn deploy_saved_patch(
    runtime: &mut Deployer,
    profile: &Profile,
    patch: SavedPatch,
    mut applied: impl FnMut(&mut Deployer) -> Result<bool>,
) -> Result<()> {
    for attempt in 0..2 {
        let success = match patch {
            SavedPatch::Schemes => runtime.deploy_workspace()?,
            SavedPatch::Frontend => super::frontend::deploy(runtime, profile)?,
            SavedPatch::RabbitRender => {
                let paths = profile.settings()?;
                crate::frontend_deploy::compile_rabbit(
                    Path::new(paths.shared_data_dir),
                    Path::new(paths.user_data_dir),
                    |file, key| runtime.deploy_config_file(file, key),
                )?
            }
        };
        if !success {
            return Err(Error::DeploymentFailed {
                patch: patch.file(),
            });
        }
        if applied(runtime)? {
            return Ok(());
        }
        if attempt == 0 {
            let paths = profile.settings()?;
            let user = Path::new(paths.user_data_dir);
            match patch {
                SavedPatch::Schemes => refresh_patch_timestamp(&user.join(patch.file()))?,
                SavedPatch::RabbitRender => refresh_patch_timestamp(&user.join(patch.file()))?,
                SavedPatch::Frontend => {
                    let rabbit = crate::frontend_deploy::rabbit_source_available(
                        Path::new(paths.shared_data_dir),
                        user,
                    );
                    for name in ["weasel.custom.yaml", "rabbit.custom.yaml"] {
                        if name == "rabbit.custom.yaml" && !rabbit {
                            continue;
                        }
                        let path = user.join(name);
                        if path.try_exists()? {
                            refresh_patch_timestamp(&path)?;
                        }
                    }
                }
            }
        }
    }
    Err(Error::DeploymentNotApplied {
        patch: patch.file(),
    })
}

fn refresh_patch_timestamp(path: &Path) -> Result<()> {
    let file = OpenOptions::new().write(true).open(path)?;
    let previous = file
        .metadata()?
        .modified()?
        .duration_since(UNIX_EPOCH)?
        .as_secs();
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?;
    // Sleep only if the previous timestamp is in the current second. Leave a
    // small margin past the boundary for native file-clock conversion.
    let margin = Duration::from_millis(20);
    let fraction = Duration::from_nanos(u64::from(now.subsec_nanos()));
    if previous == now.as_secs() {
        std::thread::sleep(Duration::from_secs(1) - fraction + margin);
    } else if fraction < margin {
        std::thread::sleep(margin - fraction);
    }
    let modified = SystemTime::now();
    if modified.duration_since(UNIX_EPOCH)?.as_secs() == previous {
        return Err(Error::TimestampNotAdvanced);
    }
    file.set_modified(modified)?;
    if file
        .metadata()?
        .modified()?
        .duration_since(UNIX_EPOCH)?
        .as_secs()
        == previous
    {
        return Err(Error::TimestampNotUpdated);
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeSlot {
    Light,
    Dark,
}

impl ThemeSlot {
    fn key(self) -> &'static str {
        match self {
            Self::Light => "style/color_scheme",
            Self::Dark => "style/color_scheme_dark",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Themes {
    pub available: Vec<(String, String)>,
    pub light: Option<String>,
    pub dark: Option<String>,
}

/// Reads deployed themes from the same merged configuration as the panel.
pub fn themes(runtime: &mut Deployer, profile: &Profile) -> Result<Themes> {
    let settings = super::frontend::effective_settings(runtime, profile)?;
    let mut available = Vec::new();
    for id in settings.map_keys("preset_color_schemes")? {
        // Include unnamed presets too; the ID remains a usable label.
        let name = settings
            .string(&format!("preset_color_schemes/{id}/name"))?
            .unwrap_or_else(|| id.clone());
        available.push((id, name));
    }
    available.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(Themes {
        available,
        light: settings
            .string(ThemeSlot::Light.key())?
            .filter(|s| !s.is_empty()),
        dark: settings
            .string(ThemeSlot::Dark.key())?
            .filter(|s| !s.is_empty()),
    })
}

pub fn set_themes(
    runtime: &mut Deployer,
    profile: &Profile,
    light: Option<&str>,
    dark: Option<&str>,
) -> Result<()> {
    let selections = [(ThemeSlot::Light, light), (ThemeSlot::Dark, dark)];
    let requested = || {
        selections
            .into_iter()
            .filter_map(|(slot, id)| Some((slot.key(), id?)))
    };
    let changes = {
        let settings = super::frontend::effective_settings(runtime, profile)?;
        let available = settings.map_keys("preset_color_schemes")?;
        // Validate every choice before staging a change to either slot.
        for (_, id) in requested() {
            if !available.iter().any(|preset| preset == id) {
                return Err(Error::UnknownTheme(id.to_owned()));
            }
        }
        let mut changes = Vec::new();
        for (key, id) in requested() {
            if settings.string(key)?.as_deref() != Some(id) {
                changes.push((key.to_owned(), id.to_owned()));
            }
        }
        changes
    };
    if changes.is_empty() {
        return Ok(());
    }
    super::frontend::write_changes(runtime, profile, &changes)?;
    deploy_saved_patch(runtime, profile, SavedPatch::Frontend, |runtime| {
        let settings = super::frontend::effective_settings(runtime, profile)?;
        for (key, id) in requested() {
            if settings.string(key)?.as_deref() != Some(id) {
                return Ok(false);
            }
        }
        Ok(true)
    })
}

pub fn schemas(runtime: &mut Deployer) -> Result<SchemaSelection> {
    Ok(runtime.switcher_schemas()?)
}

pub fn set_schemas(runtime: &mut Deployer, profile: &Profile, ids: &[String]) -> Result<()> {
    if !ids.is_empty() && ids == runtime.switcher_schemas()?.enabled {
        return Ok(());
    }
    runtime.save_switcher_schemas(ids)?;
    deploy_saved_patch(runtime, profile, SavedPatch::Schemes, |runtime| {
        Ok(runtime.switcher_schemas()?.enabled == ids)
    })
}
