use super::Style;
use super::color::{ColorFormat, blend_colors, parse_color};

/// Config lookups are typed. The byte limits include the legacy terminator
/// room and are part of the adapter contract, not a YAML parser of our own.
pub trait Config {
    /// Reads into caller storage so walking a theme does not allocate per key.
    fn text<'a>(&self, key: &str, buffer: &'a mut [u8]) -> Option<&'a [u8]>;
    fn integer(&self, key: &str) -> Option<i32>;
    fn boolean(&self, key: &str) -> Option<bool>;
}

const VERTICAL: i32 = 0;
const HORIZONTAL: i32 = 1;
const VERTICAL_TEXT: i32 = 2;
const VERTICAL_FULLSCREEN: i32 = 3;
const HORIZONTAL_FULLSCREEN: i32 = 4;
const VERTICAL_TEXT_FULLSCREEN: i32 = 5;

fn int(cfg: &impl Config, key: &str, alias: Option<&str>, previous: i32, absolute: bool) -> i32 {
    let value = cfg
        .integer(key)
        .or_else(|| alias.and_then(|alias| cfg.integer(alias)))
        .unwrap_or(previous);
    if absolute {
        value.wrapping_abs()
    } else {
        value
    }
}

fn flag(cfg: &impl Config, key: &str, initialize: bool, previous: bool) -> bool {
    cfg.boolean(key).unwrap_or(!initialize && previous)
}

fn choice(cfg: &impl Config, key: &str, values: &[(&[u8], i32)], previous: i32) -> i32 {
    cfg.text(key, &mut [0; 255])
        .and_then(|v| values.iter().find(|(name, _)| *name == v))
        .map_or(previous, |(_, value)| *value)
}

fn wide_text(cfg: &impl Config, key: &str) -> Option<Vec<u16>> {
    cfg.text(key, &mut [0; 2047])
        .map(|v| String::from_utf8_lossy(v).encode_utf16().collect())
}

// The old Windows regex trims ASCII whitespace at the ends and around ','/':',
// but it does not collapse spaces inside a font family name.
fn normalize_font(font: &mut Vec<u16>) {
    let is_space = |c: u16| matches!(c, 9..=13 | 32);
    let is_separator = |c| matches!(c, 44 | 58);
    let mut out = Vec::with_capacity(font.len());
    let mut spaces = Vec::new();
    for &c in font.iter() {
        if is_space(c) {
            spaces.push(c);
        } else {
            if !is_separator(c) && out.last().is_some_and(|prev| !is_separator(*prev)) {
                out.append(&mut spaces);
            } else {
                spaces.clear();
            }
            out.push(c);
        }
    }
    *font = out;
}

/// Applies a base config or schema overlay to a snapshot without touching
/// client-owned fields. An explicit theme overrides the active theme.
pub fn apply_style(cfg: &impl Config, style: &mut Style, initialize: bool, theme: &[u8]) {
    if let Some(font) = wide_text(cfg, "style/font_face") {
        style.font_face = font;
    }
    normalize_font(&mut style.font_face);
    for (key, target) in [
        ("style/label_font_face", &mut style.label_font_face),
        ("style/comment_font_face", &mut style.comment_font_face),
    ] {
        if let Some(font) = wide_text(cfg, key) {
            *target = font;
        } else if initialize {
            target.clone_from(&style.font_face);
        }
        normalize_font(target);
        if target.is_empty() {
            target.clone_from(&style.font_face);
        }
    }

    let s = &mut style.values;
    s.font_point = int(cfg, "style/font_point", None, s.font_point, false);
    if s.font_point <= 0 {
        s.font_point = 12;
    }
    s.label_font_point = int(
        cfg,
        "style/label_font_point",
        Some("style/font_point"),
        s.label_font_point,
        true,
    );
    s.comment_font_point = int(
        cfg,
        "style/comment_font_point",
        Some("style/font_point"),
        s.comment_font_point,
        true,
    );
    s.candidate_abbreviate_length = int(
        cfg,
        "style/candidate_abbreviate_length",
        None,
        s.candidate_abbreviate_length,
        true,
    );

    macro_rules! flags {
        ($($field:ident),+ $(,)?) => {$(
            s.$field = flag(cfg, concat!("style/", stringify!($field)), initialize, s.$field);
        )+};
    }
    flags!(
        inline_preedit,
        vertical_auto_reverse,
        display_tray_icon,
        ascii_tip_follow_cursor,
        paging_on_scroll,
        click_to_capture,
        vertical_right_to_left,
        enhanced_position
    );

    s.preedit_type = choice(
        cfg,
        "style/preedit_type",
        &[(b"composition", 0), (b"preview", 1), (b"preview_all", 2)],
        s.preedit_type,
    );
    s.antialias_mode = choice(
        cfg,
        "style/antialias_mode",
        &[
            (b"force_dword", -1),
            (b"cleartype", 1),
            (b"grayscale", 2),
            (b"aliased", 3),
            (b"default", 0),
        ],
        s.antialias_mode,
    );
    s.hover_type = choice(
        cfg,
        "style/hover_type",
        &[(b"none", 0), (b"semi_hilite", 1), (b"hilite", 2)],
        s.hover_type,
    );
    s.align_type = choice(
        cfg,
        "style/layout/align_type",
        &[(b"top", 2), (b"center", 1), (b"bottom", 0)],
        s.align_type,
    );

    match cfg.boolean("style/horizontal") {
        Some(true) => s.layout_type = HORIZONTAL,
        Some(false) => s.layout_type = VERTICAL,
        None if initialize => s.layout_type = VERTICAL,
        None => {}
    }
    let fullscreen = cfg.boolean("style/fullscreen").unwrap_or(false);
    let vertical_text = cfg.boolean("style/vertical_text").unwrap_or(false);
    if vertical_text {
        s.layout_type = if fullscreen {
            VERTICAL_TEXT_FULLSCREEN
        } else {
            VERTICAL_TEXT
        };
    } else if fullscreen {
        s.layout_type = if s.layout_type == HORIZONTAL {
            HORIZONTAL_FULLSCREEN
        } else {
            VERTICAL_FULLSCREEN
        };
    }
    s.vertical_text_left_to_right = flag(
        cfg,
        "style/vertical_text_left_to_right",
        false,
        s.vertical_text_left_to_right,
    );
    s.vertical_text_with_wrap = flag(
        cfg,
        "style/vertical_text_with_wrap",
        false,
        s.vertical_text_with_wrap,
    );
    let vertical_orientation =
        cfg.text("style/text_orientation", &mut [0; 255]) == Some(b"vertical");
    if vertical_orientation {
        s.layout_type = if fullscreen {
            VERTICAL_TEXT_FULLSCREEN
        } else {
            VERTICAL_TEXT
        };
    }
    if let Some(value) = wide_text(cfg, "style/label_format") {
        style.label_text_format = value;
    }
    if let Some(value) = wide_text(cfg, "style/mark_text") {
        style.mark_text = value;
    }
    s.reserve_mark_space = flag(
        cfg,
        "style/layout/reserve_mark_space",
        initialize,
        s.reserve_mark_space,
    );

    macro_rules! layout_int {
        ($field:ident, $key:literal, $alias:expr, $absolute:literal) => {
            s.$field = int(
                cfg,
                concat!("style/layout/", $key),
                $alias,
                s.$field,
                $absolute,
            );
        };
    }
    layout_int!(baseline, "baseline", None, true);
    layout_int!(linespacing, "linespacing", None, true);
    layout_int!(min_width, "min_width", None, true);
    layout_int!(max_width, "max_width", None, true);
    layout_int!(min_height, "min_height", None, true);
    layout_int!(max_height, "max_height", None, true);

    s.layout_type = choice(
        cfg,
        "style/layout/type",
        &[
            (b"vertical", VERTICAL),
            (b"horizontal", HORIZONTAL),
            (b"vertical_text", VERTICAL_TEXT),
            (b"vertical+fullscreen", VERTICAL_FULLSCREEN),
            (b"horizontal+fullscreen", HORIZONTAL_FULLSCREEN),
            (b"vertical_text+fullscreen", VERTICAL_TEXT_FULLSCREEN),
        ],
        s.layout_type,
    );
    // Legacy fullscreen + vertical-text keys override even an explicit layout.
    if fullscreen && (vertical_text || vertical_orientation) {
        s.layout_type = VERTICAL_TEXT_FULLSCREEN;
    }
    if matches!(s.layout_type, HORIZONTAL_FULLSCREEN | VERTICAL_FULLSCREEN) {
        s.max_width = 0;
        s.inline_preedit = false;
    }

    layout_int!(border, "border", Some("style/layout/border_width"), true);
    layout_int!(margin_x, "margin_x", None, false);
    layout_int!(margin_y, "margin_y", None, false);
    layout_int!(spacing, "spacing", None, true);
    layout_int!(candidate_spacing, "candidate_spacing", None, true);
    layout_int!(hilite_spacing, "hilite_spacing", None, true);
    layout_int!(
        hilite_padding_x,
        "hilite_padding_x",
        Some("style/layout/hilite_padding"),
        true
    );
    layout_int!(
        hilite_padding_y,
        "hilite_padding_y",
        Some("style/layout/hilite_padding"),
        true
    );
    layout_int!(shadow_radius, "shadow_radius", None, true);
    layout_int!(shadow_offset_x, "shadow_offset_x", None, false);
    layout_int!(shadow_offset_y, "shadow_offset_y", None, false);
    layout_int!(
        round_corner,
        "hilited_corner_radius",
        Some("style/layout/round_corner"),
        true
    );
    layout_int!(
        round_corner_ex,
        "corner_radius",
        Some("style/layout/round_corner"),
        true
    );

    let (px, py) = (s.hilite_padding_x, s.hilite_padding_y);
    let (dx, dy) = (px.wrapping_mul(2), py.wrapping_mul(2));
    if s.layout_type == VERTICAL_TEXT {
        s.spacing = s.spacing.max(dx);
        s.candidate_spacing = s.candidate_spacing.max(dx);
        if s.vertical_text_with_wrap {
            s.candidate_spacing = s.candidate_spacing.max(dy);
        }
        if !s.inline_preedit {
            s.hilite_spacing = s.hilite_spacing.max(py);
        }
    } else {
        s.spacing = s.spacing.max(dy);
        s.candidate_spacing =
            s.candidate_spacing
                .max(if matches!(s.layout_type, VERTICAL_FULLSCREEN | VERTICAL) {
                    dy
                } else {
                    dx
                });
        if !s.inline_preedit {
            s.hilite_spacing = s.hilite_spacing.max(px);
        }
    }
    if s.layout_type == VERTICAL_TEXT_FULLSCREEN {
        s.max_height = 0;
    }
    let margin = |value: i32, padding: i32| {
        (if value < 0 { -1i32 } else { 1 }).wrapping_mul(padding.max(value.wrapping_abs()))
    };
    s.margin_x = margin(s.margin_x, px);
    s.margin_y = margin(s.margin_y, py);
    if initialize || !theme.is_empty() {
        apply_colors(cfg, style, theme);
    }
}

/// Applies only colors. With no explicit or configured theme, leaves the
/// existing colors untouched and returns false.
pub fn apply_colors(cfg: &impl Config, style: &mut Style, theme: &[u8]) -> bool {
    let mut configured = [0; 255];
    let theme = if theme.is_empty() {
        let Some(name) = cfg.text("style/color_scheme", &mut configured) else {
            return false;
        };
        name
    } else {
        theme
    };
    let name = String::from_utf8_lossy(theme);
    let mut key = String::with_capacity("preset_color_schemes/".len() + name.len() + 40);
    key.push_str("preset_color_schemes/");
    key.push_str(&name);
    key.push('/');
    let prefix_len = key.len();
    key.push_str("color_format");
    let fmt = ColorFormat::from_config(cfg.text(&key, &mut [0; 255]));
    let mut buffer = [0; 256];
    let s = &mut style.values;
    macro_rules! color {
        ($key:literal, $field:ident, $fallback:expr) => {
            key.truncate(prefix_len);
            key.push_str($key);
            s.$field = cfg
                .text(&key, &mut buffer)
                .and_then(|v| parse_color(v, fmt))
                .unwrap_or_else(|| $fallback);
        };
    }
    color!("back_color", back_color, 0xffffffff);
    color!("shadow_color", shadow_color, 0);
    color!("prevpage_color", prevpage_color, 0);
    color!("nextpage_color", nextpage_color, 0);
    color!("text_color", text_color, 0xff000000);
    color!("candidate_text_color", candidate_text_color, s.text_color);
    color!("candidate_back_color", candidate_back_color, 0);
    color!("border_color", border_color, s.text_color);
    color!("hilited_text_color", hilited_text_color, s.text_color);
    color!("hilited_back_color", hilited_back_color, s.back_color);
    color!(
        "hilited_candidate_text_color",
        hilited_candidate_text_color,
        s.hilited_text_color
    );
    color!(
        "hilited_candidate_back_color",
        hilited_candidate_back_color,
        s.hilited_back_color
    );
    color!(
        "hilited_candidate_shadow_color",
        hilited_candidate_shadow_color,
        0
    );
    color!("hilited_shadow_color", hilited_shadow_color, 0);
    color!("candidate_shadow_color", candidate_shadow_color, 0);
    color!("candidate_border_color", candidate_border_color, 0);
    color!(
        "hilited_candidate_border_color",
        hilited_candidate_border_color,
        0
    );
    color!(
        "label_color",
        label_text_color,
        blend_colors(s.candidate_text_color, s.candidate_back_color)
    );
    color!(
        "hilited_label_color",
        hilited_label_text_color,
        blend_colors(
            s.hilited_candidate_text_color,
            s.hilited_candidate_back_color
        )
    );
    color!("comment_text_color", comment_text_color, s.label_text_color);
    color!(
        "hilited_comment_text_color",
        hilited_comment_text_color,
        s.hilited_label_text_color
    );
    color!("hilited_mark_color", hilited_mark_color, 0);
    true
}
