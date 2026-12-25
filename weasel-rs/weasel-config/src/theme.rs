//! Preset-only color overrides. The preview and persistence use the same
//! deployed snapshot; no selection or global layout is edited here.
use std::{collections::BTreeMap, fs, path::Path};

use rime_api::Deployer;
use weasel_core::{ColorFormat, parse_color};

use crate::config::{Error, Result};
use crate::deployer::{self, profile::Profile};

pub const SYSTEM_COLORS: [&str; 9] = [
    "system.accent",
    "system.accent_light1",
    "system.accent_light2",
    "system.accent_light3",
    "system.accent_dark1",
    "system.accent_dark2",
    "system.accent_dark3",
    "system.foreground",
    "system.background",
];

pub fn color_keys() -> impl Iterator<Item = &'static str> {
    include_str!("../../../include/WeaselThemeColorKeys.inc")
        .lines()
        .filter_map(|line| line.strip_prefix("THEME_COLOR(")?.strip_suffix(')'))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeColorValue {
    pub key: String,
    pub value: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ThemeEdit {
    pub id: String,
    pub name: String,
    pub format: ColorFormat,
    pub colors: Vec<ThemeColorValue>,
    pub rabbit_available: bool,
    /// Immutable snapshot of the merged YAML, consumed only by the native
    /// preview's independent config object (not the live Rime service).
    pub preview_yaml: String,
}

impl ThemeEdit {
    /// Accept the same literal formats as the candidate window and unmodified
    /// dynamic color references. Empty text is a draft reset, not a patch.
    pub fn valid_color(&self, value: &str) -> bool {
        (self.rabbit_available || !SYSTEM_COLORS.contains(&value))
            && valid_color(value, self.format)
    }
    /// Decode a literal in this preset's channel order (system tokens are
    /// resolved by the native preview rather than converted to fixed values).
    pub fn literal_abgr(&self, value: &str) -> Option<u32> {
        parse_color(value.as_bytes(), self.format)
    }
    /// Encode a packed ABGR color in the preset's original channel order.
    pub fn encode_color(&self, abgr: u32) -> String {
        encode_color(abgr, self.format)
    }

    pub fn changes(&self, draft: &BTreeMap<String, String>) -> Result<Vec<(String, String)>> {
        let mut result = Vec::new();
        for (key, value) in draft {
            if !color_keys().any(|allowed| allowed == key) {
                return Err(invalid("unknown color key"));
            }
            let original = self
                .colors
                .iter()
                .find(|color| color.key == *key)
                .ok_or_else(|| invalid("unknown color key"))?;
            if !self.rabbit_available && SYSTEM_COLORS.contains(&value.as_str()) {
                return Err(Error::RabbitUnavailable);
            }
            if !self.valid_color(value) {
                return Err(invalid("invalid color value"));
            }
            if original.value.as_deref() != Some(value) {
                result.push((key.clone(), value.clone()));
            }
        }
        Ok(result)
    }
}

fn invalid(message: &str) -> Error {
    Error::Io(std::io::Error::new(
        std::io::ErrorKind::InvalidInput,
        message,
    ))
}

fn valid_color(value: &str, format: ColorFormat) -> bool {
    SYSTEM_COLORS.contains(&value) || parse_color(value.as_bytes(), format).is_some()
}

fn encode_color(abgr: u32, format: ColorFormat) -> String {
    let value = match format {
        ColorFormat::Abgr => abgr,
        ColorFormat::Argb => abgr & 0xff00_ff00 | (abgr & 0xff) << 16 | (abgr >> 16) & 0xff,
        ColorFormat::Rgba => abgr.swap_bytes(),
    };
    format!("0x{value:08X}")
}

fn prefix(id: &str) -> Result<String> {
    if id.is_empty() || id.contains(['/', '\0']) {
        return Err(invalid("invalid theme ID"));
    }
    Ok(format!("preset_color_schemes/{id}"))
}

fn read_snapshot(shared: &Path, user: &Path, id: &str) -> std::io::Result<String> {
    match fs::read_to_string(user.join(format!("build/{id}.yaml"))) {
        Err(error) if id == "weasel" && error.kind() == std::io::ErrorKind::NotFound => {
            fs::read_to_string(shared.join("weasel.yaml"))
        }
        result => result,
    }
}

pub(crate) fn read(profile: &Profile, id: &str) -> Result<ThemeEdit> {
    let paths = profile.settings()?;
    let mut runtime = deployer::open(profile.settings()?)?;
    let frontend = deployer::frontend::effective_id(&mut runtime, profile)?;
    let preview_yaml = read_snapshot(
        Path::new(paths.shared_data_dir),
        Path::new(paths.user_data_dir),
        frontend,
    )?;
    let prefix = prefix(id)?;
    let settings = runtime.user_settings(frontend, "Weasel::Config")?;
    if !settings
        .map_keys("preset_color_schemes")?
        .iter()
        .any(|entry| entry == id)
    {
        return Err(invalid("unknown theme"));
    }
    let name = settings
        .string(&format!("{prefix}/name"))?
        .unwrap_or_else(|| id.to_owned());
    let format = match settings
        .string(&format!("{prefix}/color_format"))?
        .as_deref()
    {
        Some("argb") => ColorFormat::Argb,
        Some("rgba") => ColorFormat::Rgba,
        _ => ColorFormat::Abgr,
    };
    let colors = color_keys()
        .map(|key| {
            Ok(ThemeColorValue {
                key: key.to_owned(),
                value: settings.string(&format!("{prefix}/{key}"))?,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(ThemeEdit {
        rabbit_available: frontend == "rabbit",
        id: id.to_owned(),
        name,
        format,
        colors,
        preview_yaml,
    })
}

pub(crate) fn apply(
    profile: &Profile,
    edit: &ThemeEdit,
    draft: &BTreeMap<String, String>,
) -> Result<()> {
    let changes = edit.changes(draft)?;
    if changes.is_empty() {
        return Ok(());
    }
    let mut runtime = deployer::open(profile.settings()?)?;
    apply_changes(&mut runtime, profile, edit, &changes)
}

fn apply_changes(
    runtime: &mut Deployer,
    profile: &Profile,
    edit: &ThemeEdit,
    changes: &[(String, String)],
) -> Result<()> {
    let prefix = prefix(&edit.id)?;
    {
        let settings = deployer::frontend::effective_settings(runtime, profile)?;
        if !settings
            .map_keys("preset_color_schemes")?
            .iter()
            .any(|id| id == &edit.id)
        {
            return Err(invalid("theme no longer exists"));
        }
        let format = match settings
            .string(&format!("{prefix}/color_format"))?
            .as_deref()
        {
            Some("argb") => ColorFormat::Argb,
            Some("rgba") => ColorFormat::Rgba,
            _ => ColorFormat::Abgr,
        };
        if format != edit.format {
            return Err(invalid("theme color format changed; reopen the editor"));
        }
        // Reject stale drafts before writing anything, including if another
        // tool changed a color after this editor opened.
        for (key, _) in changes {
            let old = edit
                .colors
                .iter()
                .find(|entry| entry.key == *key)
                .ok_or_else(|| invalid("unknown color key"))?;
            if settings.string(&format!("{prefix}/{key}"))? != old.value {
                return Err(invalid("theme changed; reopen the editor"));
            }
        }
    }
    let paths = changes
        .iter()
        .map(|(key, value)| (format!("{prefix}/{key}"), value.clone()))
        .collect::<Vec<_>>();
    deployer::frontend::write_changes(runtime, profile, &paths)?;
    deployer::configuration::deploy_saved_patch(
        runtime,
        profile,
        deployer::configuration::SavedPatch::Frontend,
        |runtime| {
            let settings = deployer::frontend::effective_settings(runtime, profile)?;
            for (key, value) in changes {
                if settings.string(&format!("{prefix}/{key}"))?.as_deref() != Some(value) {
                    return Ok(false);
                }
            }
            Ok(true)
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_codec_preserves_channel_order_alpha_and_references() {
        for format in [ColorFormat::Abgr, ColorFormat::Argb, ColorFormat::Rgba] {
            for color in [0x7f12_3456, 0, 0xff00_0012] {
                assert_eq!(
                    parse_color(encode_color(color, format).as_bytes(), format),
                    Some(color)
                );
            }
            for token in SYSTEM_COLORS {
                assert!(valid_color(token, format));
            }
            assert!(!valid_color("system.unknown", format));
            assert!(!valid_color("0xffxyzz", format));
        }
        assert_eq!(color_keys().count(), 22);
    }

    #[test]
    fn patches_are_limited_to_the_selected_preset_colors() {
        let edit = ThemeEdit {
            rabbit_available: true,
            id: "test".into(),
            name: "Test".into(),
            format: ColorFormat::Abgr,
            colors: vec![ThemeColorValue {
                key: "back_color".into(),
                value: Some("0xff123456".into()),
            }],
            preview_yaml: String::new(),
        };
        let mut draft = BTreeMap::from([("back_color".into(), "0xff123456".into())]);
        assert!(edit.changes(&draft).unwrap().is_empty());
        draft.insert("back_color".into(), "system.accent".into());
        assert_eq!(
            edit.changes(&draft).unwrap(),
            [("back_color".into(), "system.accent".into())]
        );
        draft.insert("style/layout/type".into(), "0x112233".into());
        assert!(edit.changes(&draft).is_err());
    }
}
