//! Shared theme editor input catalog and validation.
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

    pub fn effective(self, value: Option<String>) -> Option<String> {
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
