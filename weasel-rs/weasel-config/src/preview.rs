//! Immutable preview configuration captured through the public safe Rime API.
use crate::config::{Error, Result};
use rime_api::UserSettings;
use std::{borrow::Cow, collections::BTreeMap};
use weasel_core::{
    ColorFormat, Style, StyleConfig, apply_style, parse_color,
    theme::{SYSTEM_COLORS, StyleKind, color_keys, style_fields},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PreviewScope {
    #[default]
    PresetColors,
    GlobalStyle,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Scalar {
    text: Option<String>,
    integer: Option<i32>,
    boolean: Option<bool>,
}

/// Detached, immutable values of the deployed style and selected preset.
/// No Rime handle, user file or deployer is retained by the preview.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PreviewSnapshot {
    values: BTreeMap<String, Scalar>,
}

impl PreviewSnapshot {
    pub fn read(settings: &UserSettings<'_>, preset: &str) -> Result<Self> {
        if preset.is_empty() || preset.contains(['/', '\0']) {
            return Err(invalid());
        }
        let mut snapshot = Self::default();
        // Only the renderer's style, selected preset and experimental preference
        // are needed. Read typed values through librime rather than reparse YAML.
        for section in [
            "style".to_owned(),
            "style/layout".to_owned(),
            format!("preset_color_schemes/{preset}"),
            "experimental".to_owned(),
        ] {
            for key in settings.map_keys(&section)? {
                snapshot.capture(settings, &format!("{section}/{key}"))?;
            }
        }
        for key in ["rabbit_config_version", "config_version"] {
            snapshot.capture(settings, key)?;
        }
        Ok(snapshot)
    }

    /// Capture only the preview keys from the independently compiled source.
    pub fn read_frontend(root: &crate::frontend_snapshot::Node, preset: &str) -> Result<Self> {
        use crate::frontend_snapshot::Node;
        if preset.is_empty() || preset.contains(['/', '\0']) {
            return Err(invalid());
        }
        let mut snapshot = Self::default();
        let mut capture = |key: String| {
            let item = root.get(&key);
            snapshot.values.insert(
                key,
                Scalar {
                    text: item.and_then(Node::as_str).map(str::to_owned),
                    integer: item.and_then(Node::as_i32),
                    boolean: item.and_then(Node::as_bool),
                },
            );
        };
        for section in [
            "style".to_owned(),
            "style/layout".to_owned(),
            format!("preset_color_schemes/{preset}"),
            "experimental".to_owned(),
        ] {
            if let Some(map) = root.get(&section).and_then(Node::as_map) {
                for key in map.keys() {
                    capture(format!("{section}/{key}"));
                }
            }
        }
        for key in ["rabbit_config_version", "config_version"] {
            capture(key.to_owned());
        }
        Ok(snapshot)
    }

    fn capture(&mut self, settings: &UserSettings<'_>, key: &str) -> Result<()> {
        self.values.insert(
            key.to_owned(),
            Scalar {
                text: settings.string(key)?,
                integer: settings.integer(key)?,
                boolean: settings.boolean(key)?,
            },
        );
        Ok(())
    }

    pub fn rabbit_available(&self) -> bool {
        self.raw_text("rabbit_config_version") == Some("1")
            && self
                .raw_text("config_version")
                .is_some_and(|v| !v.is_empty())
    }

    fn raw_text(&self, key: &str) -> Option<&str> {
        self.values.get(key)?.text.as_deref()
    }

    pub fn resolve(
        &self,
        preset: &str,
        changes: &BTreeMap<String, String>,
        scope: PreviewScope,
        palette: [u32; 9],
    ) -> Result<ResolvedPreview> {
        resolve(self, preset, changes, scope, palette)
    }
}

struct Document {
    snapshot: PreviewSnapshot,
}

impl Document {
    fn set(&mut self, key: &str, value: &str, kind: StyleKind) -> Result<()> {
        let scalar = Scalar {
            text: Some(value.to_owned()),
            integer: match kind {
                StyleKind::Integer => Some(value.parse().map_err(|_| invalid())?),
                _ => None,
            },
            boolean: match kind {
                StyleKind::Boolean => Some(value == "true"),
                _ => None,
            },
        };
        self.snapshot.values.insert(key.to_owned(), scalar);
        Ok(())
    }

    fn format(&self, prefix: &str) -> ColorFormat {
        match self.snapshot.raw_text(&format!("{prefix}/color_format")) {
            Some("argb") => ColorFormat::Argb,
            Some("rgba") => ColorFormat::Rgba,
            _ => ColorFormat::Abgr,
        }
    }
}

impl StyleConfig for Document {
    fn text(&self, key: &str) -> Option<Cow<'_, str>> {
        self.snapshot.raw_text(key).map(Cow::Borrowed)
    }
    fn integer(&self, key: &str) -> Option<i32> {
        self.snapshot.values.get(key)?.integer
    }
    fn boolean(&self, key: &str) -> Option<bool> {
        self.snapshot.values.get(key)?.boolean
    }
}

pub struct ResolvedPreview {
    pub style: Style,
    pub colors: Vec<u32>,
    pub vello: bool,
    pub gpu: String,
}

fn invalid() -> Error {
    std::io::Error::new(
        std::io::ErrorKind::InvalidInput,
        "invalid candidate preview configuration",
    )
    .into()
}

fn resolve(
    snapshot: &PreviewSnapshot,
    preset: &str,
    changes: &BTreeMap<String, String>,
    scope: PreviewScope,
    palette: [u32; 9],
) -> Result<ResolvedPreview> {
    if preset.is_empty()
        || preset.contains(['/', '\0'])
        || changes
            .iter()
            .any(|(key, value)| key.contains('\0') || value.contains('\0'))
    {
        return Err(invalid());
    }
    let vello = snapshot.rabbit_available()
        && snapshot.raw_text("experimental/render_backend") == Some("vello");
    let gpu = snapshot
        .raw_text("experimental/vello_gpu_backend")
        .unwrap_or_default()
        .to_owned();
    let mut cfg = Document {
        snapshot: snapshot.clone(),
    };
    let prefix = format!("preset_color_schemes/{preset}");
    let format = cfg.format(&prefix);
    for (key, value) in changes {
        if scope == PreviewScope::GlobalStyle {
            let field = style_fields().find(|f| f.key == key).ok_or(invalid())?;
            if !field.valid(value) {
                return Err(invalid());
            }
            if key == "style/layout/type" {
                cfg.set("style/fullscreen", "false", StyleKind::Boolean)?;
                cfg.set("style/vertical_text", "false", StyleKind::Boolean)?;
                cfg.set("style/text_orientation", "", StyleKind::Text)?;
            }
            cfg.set(key, value, field.kind)?;
        } else {
            if !color_keys().any(|k| k == key)
                || !(SYSTEM_COLORS.contains(&value.as_str())
                    || parse_color(value.as_bytes(), format).is_some())
            {
                return Err(invalid());
            }
            cfg.set(&format!("{prefix}/{key}"), value, StyleKind::Text)?;
        }
    }
    let mut style = Style::default();
    apply_style(
        &weasel_core::PaletteConfig::new(&cfg, palette),
        &mut style,
        true,
        preset.as_bytes(),
    );
    if style.font_face.is_empty() {
        style.font_face = "Microsoft YaHei".encode_utf16().collect();
    }
    if style.label_font_face.is_empty() {
        style.label_font_face = style.font_face.clone();
    }
    if style.comment_font_face.is_empty() {
        style.comment_font_face = style.font_face.clone();
    }
    style.client_caps |= 1;
    if (3..=5).contains(&style.values.layout_type) {
        style.values.layout_type -= 3;
    }
    let v = &style.values;
    let colors = color_keys()
        .map(|key| {
            Some(match key {
                "back_color" => v.back_color,
                "shadow_color" => v.shadow_color,
                "prevpage_color" => v.prevpage_color,
                "nextpage_color" => v.nextpage_color,
                "text_color" => v.text_color,
                "candidate_text_color" => v.candidate_text_color,
                "candidate_back_color" => v.candidate_back_color,
                "border_color" => v.border_color,
                "hilited_text_color" => v.hilited_text_color,
                "hilited_back_color" => v.hilited_back_color,
                "hilited_candidate_text_color" => v.hilited_candidate_text_color,
                "hilited_candidate_back_color" => v.hilited_candidate_back_color,
                "hilited_candidate_shadow_color" => v.hilited_candidate_shadow_color,
                "hilited_shadow_color" => v.hilited_shadow_color,
                "candidate_shadow_color" => v.candidate_shadow_color,
                "candidate_border_color" => v.candidate_border_color,
                "hilited_candidate_border_color" => v.hilited_candidate_border_color,
                "label_color" => v.label_text_color,
                "hilited_label_color" => v.hilited_label_text_color,
                "comment_text_color" => v.comment_text_color,
                "hilited_comment_text_color" => v.hilited_comment_text_color,
                "hilited_mark_color" => v.hilited_mark_color,
                _ => return None,
            })
        })
        .collect::<Option<Vec<_>>>()
        .ok_or(invalid())?;
    Ok(ResolvedPreview {
        style,
        colors,
        vello,
        gpu,
    })
}

#[cfg(test)]
mod long_strings_tests {
    use super::*;

    #[test]
    fn preview_preserves_complete_font_fallback() {
        let font = format!("{}Microsoft YaHei", "Segoe UI Emoji:2600:2600,".repeat(180));
        let changed = BTreeMap::from([("style/font_face".to_owned(), font.clone())]);
        let preview = PreviewSnapshot::default()
            .resolve("test", &changed, PreviewScope::GlobalStyle, [0; 9])
            .unwrap();
        assert_eq!(
            preview.style.font_face,
            font.encode_utf16().collect::<Vec<_>>()
        );
    }
}
