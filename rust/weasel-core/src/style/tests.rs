use super::{Config, Style, apply_colors, apply_style};
use std::collections::BTreeMap;

#[derive(Default)]
struct Fixture {
    text: BTreeMap<&'static str, &'static str>,
    ints: BTreeMap<&'static str, i32>,
    flags: BTreeMap<&'static str, bool>,
}
impl Config for Fixture {
    fn text<'a>(&self, key: &str, buffer: &'a mut [u8]) -> Option<&'a [u8]> {
        let text = self.text.get(key)?.as_bytes();
        let length = text.len().min(buffer.len());
        buffer[..length].copy_from_slice(&text[..length]);
        Some(&buffer[..length])
    }
    fn integer(&self, key: &str) -> Option<i32> {
        self.ints.get(key).copied()
    }
    fn boolean(&self, key: &str) -> Option<bool> {
        self.flags.get(key).copied()
    }
}

#[test]
fn font_inheritance_and_base_vs_overlay() {
    let cfg = Fixture {
        text: [
            ("style/font_face", "  等距 螢幕 : 1,  Example Font\t"),
            ("style/comment_font_face", "  "),
            ("style/mark_text", "🐟"),
        ]
        .into(),
        ints: [("style/font_point", -16)].into(),
        flags: [("style/inline_preedit", true)].into(),
    };
    let mut s = Style::default();
    apply_style(&cfg, &mut s, true, b"");
    let expected: Vec<_> = "等距 螢幕:1,Example Font".encode_utf16().collect();
    assert_eq!(s.font_face, expected);
    assert_eq!(s.label_font_face, expected);
    assert_eq!(s.comment_font_face, expected);
    assert_eq!(s.mark_text, "🐟".encode_utf16().collect::<Vec<_>>());
    assert_eq!((s.values.font_point, s.values.label_font_point), (12, 16));
    assert!(s.values.inline_preedit);

    apply_style(&Fixture::default(), &mut s, false, b"");
    assert!(s.values.inline_preedit);
    assert_eq!(s.font_face, expected);
    apply_style(&Fixture::default(), &mut s, true, b"");
    assert!(!s.values.inline_preedit);
}

#[test]
fn fullscreen_precedence_and_padding_rules() {
    let cfg = Fixture {
        text: [
            ("style/layout/type", "horizontal"),
            ("style/text_orientation", "vertical"),
        ]
        .into(),
        ints: [
            ("style/layout/max_height", 80),
            ("style/layout/max_width", 70),
            ("style/layout/border_width", -3),
            ("style/layout/round_corner", -5),
            ("style/layout/hilite_padding", 4),
            ("style/layout/margin_x", -2),
        ]
        .into(),
        flags: [("style/fullscreen", true)].into(),
    };
    let mut s = Style::default();
    apply_style(&cfg, &mut s, true, b"");
    let v = &s.values;
    assert_eq!((v.layout_type, v.max_width, v.max_height), (5, 70, 0));
    assert_eq!((v.border, v.round_corner, v.round_corner_ex), (3, 5, 5));
    assert_eq!((v.margin_x, v.margin_y), (-4, 4));
    assert_eq!(
        (v.spacing, v.candidate_spacing, v.hilite_spacing),
        (8, 8, 4)
    );
}

#[test]
fn explicit_theme_wins_and_missing_theme_preserves_colors() {
    let mut s = Style::default();
    s.values.text_color = 123;
    assert!(!apply_colors(&Fixture::default(), &mut s, b""));
    let cfg = Fixture {
        text: [
            ("style/color_scheme", "base"),
            ("preset_color_schemes/base/text_color", "#123"),
            ("preset_color_schemes/dark/color_format", "rgba"),
            ("preset_color_schemes/dark/text_color", "#1234"),
            (
                "preset_color_schemes/dark/candidate_text_color",
                "not a color",
            ),
        ]
        .into(),
        ..Fixture::default()
    };
    apply_style(&cfg, &mut s, false, b"");
    assert_eq!(s.values.text_color, 123);
    apply_style(&cfg, &mut s, true, b"");
    assert_eq!(s.values.text_color, 0xff112233);
    apply_style(&cfg, &mut s, false, b"dark");
    assert_eq!(s.values.text_color, 0x44332211);
    assert_eq!(s.values.candidate_text_color, 0x44332211);
    assert_eq!(s.values.comment_text_color, s.values.label_text_color);
}
