//! Global style settings are deliberately separate from preset color patches.
use crate::{
    config::{Error, Result},
    deployer::{self, profile::Profile},
};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StyleKind {
    Boolean,
    Integer,
    Text,
    Choice(&'static [&'static str]),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StyleField {
    pub key: &'static str,
    pub kind: StyleKind,
}

pub fn style_fields() -> impl Iterator<Item = StyleField> {
    include_str!("../../../include/WeaselGlobalStyleFields.inc")
        .lines()
        .filter_map(|line| {
            let definition = line.strip_prefix("STYLE_FIELD(\"")?.strip_suffix(')')?;
            let (key, kind) = definition.split_once("\", ")?;
            let kind = match kind {
                "boolean" => StyleKind::Boolean,
                "integer" => StyleKind::Integer,
                "text" => StyleKind::Text,
                "layout_type" => StyleKind::Choice(&[
                    "vertical",
                    "horizontal",
                    "vertical_text",
                    "vertical+fullscreen",
                    "horizontal+fullscreen",
                    "vertical_text+fullscreen",
                ]),
                "align_type" => StyleKind::Choice(&["top", "center", "bottom"]),
                "preedit_type" => StyleKind::Choice(&["composition", "preview", "preview_all"]),
                "antialias" => StyleKind::Choice(&[
                    "default",
                    "cleartype",
                    "grayscale",
                    "aliased",
                    "force_dword",
                ]),
                "hover_type" => StyleKind::Choice(&["none", "semi_hilite", "hilite"]),
                _ => return None,
            };
            Some(StyleField { key, kind })
        })
}

impl StyleField {
    /// Fields without an equivalent in upstream Weasel.
    pub fn rabbit_extension(self) -> bool {
        self.key == "style/layout/reserve_mark_space"
    }

    fn effective(self, value: Option<String>) -> Option<String> {
        value.or_else(|| self.rabbit_extension().then(|| "false".to_owned()))
    }

    pub fn valid(self, value: &str) -> bool {
        if value.len() > 2000 || value.chars().any(char::is_control) {
            return false;
        }
        match self.kind {
            StyleKind::Boolean => matches!(value, "true" | "false"),
            StyleKind::Integer => value.parse::<i32>().is_ok_and(|number| {
                if self.key.ends_with("font_point") {
                    (0..=256).contains(&number)
                } else {
                    (-4096..=4096).contains(&number)
                }
            }),
            StyleKind::Choice(choices) => choices.contains(&value),
            StyleKind::Text if self.key == "style/label_format" => valid_label_format(value),
            StyleKind::Text => true,
        }
    }
}

// The native label formatter takes exactly one wide-string argument. Restrict
// new formats to literal text, a single optional %s, and escaped percent signs.
fn valid_label_format(value: &str) -> bool {
    if value.encode_utf16().count() > 64 {
        return false;
    }
    let mut chars = value.chars();
    let mut placeholder = false;
    while let Some(c) = chars.next() {
        if c == '%' {
            match chars.next() {
                Some('%') => {}
                Some('s') if !placeholder => placeholder = true,
                _ => return false,
            }
        }
    }
    true
}

const LEGACY_LAYOUT: [(&str, &str); 3] = [
    ("style/fullscreen", "false"),
    ("style/vertical_text", "false"),
    ("style/text_orientation", ""),
];

#[derive(Debug, Clone)]
pub struct GlobalStyleEdit {
    pub values: BTreeMap<String, Option<String>>,
    pub rabbit_available: bool,
    legacy_layout: BTreeMap<String, Option<String>>,
}

impl GlobalStyleEdit {
    pub fn supports(&self, field: StyleField) -> bool {
        !field.rabbit_extension() || self.rabbit_available
    }

    pub fn changes(&self, draft: &BTreeMap<String, String>) -> Result<Vec<(String, String)>> {
        let mut changes = Vec::new();
        for (key, value) in draft {
            let field = style_fields()
                .find(|field| field.key == key)
                .ok_or_else(|| invalid("unknown global style field"))?;
            if !self.supports(field) {
                return Err(Error::RabbitUnavailable);
            }
            if !field.valid(value) {
                return Err(invalid("invalid global style value"));
            }
            let original = self
                .values
                .get(key)
                .ok_or_else(|| invalid("unknown global style field"))?;
            if original.as_deref() != Some(value) {
                changes.push((key.clone(), value.clone()));
            }
        }
        Ok(changes)
    }
}

fn invalid(message: &str) -> Error {
    Error::Io(std::io::Error::new(
        std::io::ErrorKind::InvalidInput,
        message,
    ))
}

pub(crate) fn read(profile: &Profile) -> Result<GlobalStyleEdit> {
    let mut runtime = deployer::open(profile.settings()?)?;
    let id = deployer::frontend::effective_id(&mut runtime, profile)?;
    let settings = runtime.user_settings(id, "Weasel::Config")?;
    let values = style_fields()
        .map(|field| {
            Ok((
                field.key.into(),
                field.effective(settings.string(field.key)?),
            ))
        })
        .collect::<Result<_>>()?;
    let legacy_layout = LEGACY_LAYOUT
        .iter()
        .map(|(key, _)| Ok(((*key).into(), settings.string(key)?)))
        .collect::<Result<_>>()?;
    Ok(GlobalStyleEdit {
        rabbit_available: id == "rabbit",
        values,
        legacy_layout,
    })
}

pub(crate) fn apply(
    profile: &Profile,
    edit: &GlobalStyleEdit,
    draft: &BTreeMap<String, String>,
) -> Result<()> {
    let mut changes = edit.changes(draft)?;
    if changes.is_empty() {
        return Ok(());
    }
    let mut runtime = deployer::open(profile.settings()?)?;
    {
        let settings = deployer::frontend::effective_settings(&mut runtime, profile)?;
        // Protect both edited fields and any legacy layout switches we clear.
        for (key, _) in &changes {
            let field = style_fields()
                .find(|field| field.key == key)
                .expect("validated field");
            if field.effective(settings.string(key)?) != edit.values[key] {
                return Err(invalid("global style changed; reopen the editor"));
            }
        }
        if changes.iter().any(|(key, _)| key == "style/layout/type") {
            for (key, value) in LEGACY_LAYOUT {
                if settings.string(key)? != edit.legacy_layout[key] {
                    return Err(invalid("global layout changed; reopen the editor"));
                }
                changes.push((key.into(), value.into()));
            }
        }
        // librime configuration scalars use their textual representation; the
        // renderer reads booleans and integers through the typed config API.
    }
    deployer::frontend::write_changes(&mut runtime, profile, &changes)?;
    deployer::configuration::deploy_saved_patch(
        &mut runtime,
        profile,
        deployer::configuration::SavedPatch::Frontend,
        |runtime| {
            let settings = deployer::frontend::effective_settings(runtime, profile)?;
            for (key, value) in &changes {
                if settings.string(key)?.as_deref() != Some(value) {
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
    fn exposed_keys_cover_legacy_style_settings_and_fonts_but_not_theme_selection() {
        let old = include_str!("../../../include/WeaselStyleKeys.h");
        let expected = old
            .lines()
            .filter_map(|line| {
                let key = line.trim().strip_prefix("{\"style/")?.split('"').next()?;
                (!matches!(key, "color_scheme" | "color_scheme_dark"))
                    .then(|| format!("style/{key}"))
            })
            .collect::<Vec<_>>();
        let fields = style_fields().collect::<Vec<_>>();
        assert_eq!(fields.len(), expected.len() + 6);
        for key in expected {
            assert!(fields.iter().any(|field| field.key == key), "missing {key}");
        }
        assert!(
            !fields
                .iter()
                .any(|field| field.key.starts_with("style/color_scheme"))
        );
    }

    #[test]
    fn validates_style_types_and_native_format_string() {
        let field = |key| style_fields().find(|field| field.key == key).unwrap();
        assert!(field("style/layout/type").valid("vertical_text+fullscreen"));
        assert!(!field("style/layout/type").valid("other"));
        assert!(field("style/inline_preedit").valid("true"));
        assert!(!field("style/inline_preedit").valid("1"));
        assert!(field("style/layout/margin_x").valid("-10"));
        assert!(!field("style/font_point").valid("999999999"));
        assert!(field("style/mark_text").valid("◇"));
        assert!(field("style/label_format").valid("%s. %%"));
        assert!(!field("style/label_format").valid("%s%s"));
        assert!(!field("style/label_format").valid("%n"));
    }
}
