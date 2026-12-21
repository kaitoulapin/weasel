use rime_api::{Deployer, SchemaSelection};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
const GENERATOR: &str = "Weasel::Config";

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
pub fn themes(runtime: &mut Deployer) -> Result<Themes> {
    let settings = runtime.user_settings("weasel", GENERATOR)?;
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

pub fn set_themes(runtime: &mut Deployer, light: Option<&str>, dark: Option<&str>) -> Result<()> {
    let selections = [(ThemeSlot::Light, light), (ThemeSlot::Dark, dark)];
    let requested = || {
        selections
            .into_iter()
            .filter_map(|(slot, id)| Some((slot.key(), id?)))
    };
    {
        let mut settings = runtime.user_settings("weasel", GENERATOR)?;
        let available = settings.map_keys("preset_color_schemes")?;
        // Validate every choice before staging a change to either slot.
        for (_, id) in requested() {
            if !available.iter().any(|preset| preset == id) {
                return Err(format!("unknown theme {id:?}").into());
            }
        }
        let mut changed = false;
        for (key, id) in requested() {
            if settings.string(key)?.as_deref() != Some(id) {
                settings.set_string(key, id)?;
                changed = true;
            }
        }
        if !changed {
            return Ok(());
        }
        settings.save()?;
    }
    // Both selections share one save and one frontend deploy. Rime can return
    // false for an already up-to-date file, so check the values afterward.
    runtime.deploy_config_file("weasel.yaml", "config_version")?;
    let settings = runtime.user_settings("weasel", GENERATOR)?;
    for (key, id) in requested() {
        if settings.string(key)?.as_deref() != Some(id) {
            return Err(
                "could not apply the theme; check the profile and redeploy to retry".into(),
            );
        }
    }
    Ok(())
}

pub fn schemas(runtime: &mut Deployer) -> Result<SchemaSelection> {
    Ok(runtime.switcher_schemas()?)
}

pub fn set_schemas(runtime: &mut Deployer, ids: &[String]) -> Result<()> {
    if !ids.is_empty() && ids == runtime.switcher_schemas()?.enabled {
        return Ok(());
    }
    runtime.save_switcher_schemas(ids)?;
    if !runtime.deploy_workspace()? || runtime.switcher_schemas()?.enabled != ids {
        return Err("scheme selection may have been saved, but deployment did not apply it; redeploy to retry".into());
    }
    Ok(())
}
