//! Parse the existing Weasel UTF-16 font descriptor, not a new syntax.
//! A colon-prefixed option is case-insensitive and the last match wins;
//! fallback ranges remain hexadecimal UTF-16 source text.
use super::super::bridge::{FontDefinition, FontMapping};
use windows::Win32::Graphics::DirectWrite::*;

const MAX_SCALAR: u32 = 0x10ffff;
const WEIGHTS: &[(&str, DWRITE_FONT_WEIGHT)] = &[
    ("thin", DWRITE_FONT_WEIGHT_THIN),
    ("extra_light", DWRITE_FONT_WEIGHT_EXTRA_LIGHT),
    ("ultra_light", DWRITE_FONT_WEIGHT_ULTRA_LIGHT),
    ("light", DWRITE_FONT_WEIGHT_LIGHT),
    ("semi_light", DWRITE_FONT_WEIGHT_SEMI_LIGHT),
    ("medium", DWRITE_FONT_WEIGHT_MEDIUM),
    ("demi_bold", DWRITE_FONT_WEIGHT_DEMI_BOLD),
    ("semi_bold", DWRITE_FONT_WEIGHT_SEMI_BOLD),
    ("bold", DWRITE_FONT_WEIGHT_BOLD),
    ("extra_bold", DWRITE_FONT_WEIGHT_EXTRA_BOLD),
    ("ultra_bold", DWRITE_FONT_WEIGHT_ULTRA_BOLD),
    ("black", DWRITE_FONT_WEIGHT_BLACK),
    ("heavy", DWRITE_FONT_WEIGHT_HEAVY),
    ("extra_black", DWRITE_FONT_WEIGHT_EXTRA_BLACK),
    ("ultra_black", DWRITE_FONT_WEIGHT_ULTRA_BLACK),
];
const STYLES: &[(&str, DWRITE_FONT_STYLE)] = &[
    ("italic", DWRITE_FONT_STYLE_ITALIC),
    ("oblique", DWRITE_FONT_STYLE_OBLIQUE),
    ("normal", DWRITE_FONT_STYLE_NORMAL),
];
const STRETCHES: &[(&str, DWRITE_FONT_STRETCH)] = &[
    ("undefined", DWRITE_FONT_STRETCH_NORMAL),
    ("ultra_condensed", DWRITE_FONT_STRETCH_ULTRA_CONDENSED),
    ("extra_condensed", DWRITE_FONT_STRETCH_EXTRA_CONDENSED),
    ("condensed", DWRITE_FONT_STRETCH_CONDENSED),
    ("semi_condensed", DWRITE_FONT_STRETCH_SEMI_CONDENSED),
    ("normal_stretch", DWRITE_FONT_STRETCH_NORMAL),
    ("medium_stretch", DWRITE_FONT_STRETCH_MEDIUM),
    ("semi_expanded", DWRITE_FONT_STRETCH_SEMI_EXPANDED),
    ("expanded", DWRITE_FONT_STRETCH_EXPANDED),
    ("extra_expanded", DWRITE_FONT_STRETCH_EXTRA_EXPANDED),
    ("ultra_expanded", DWRITE_FONT_STRETCH_ULTRA_EXPANDED),
];
fn lower(unit: u16) -> u16 {
    if (u16::from(b'A')..=u16::from(b'Z')).contains(&unit) {
        unit + 32
    } else {
        unit
    }
}
fn starts_with_ascii(units: &[u16], key: &str) -> bool {
    units.len() >= key.len()
        && units
            .iter()
            .copied()
            .map(lower)
            .zip(key.bytes())
            .all(|(a, b)| a == u16::from(b))
}
fn last_option<T: Copy>(descriptor: &[u16], options: &[(&str, T)], default: T) -> T {
    // The prior regex searched for a colon-prefixed option with no
    // trailing boundary. Keep prefix/last-match behavior and option order.
    descriptor
        .split(|c| *c == u16::from(b':'))
        .skip(1)
        .filter_map(|part| {
            options
                .iter()
                .find(|(key, _)| starts_with_ascii(part, key))
                .map(|(_, v)| *v)
        })
        .last()
        .unwrap_or(default)
}
fn hex_digit(unit: u16) -> Option<u32> {
    match lower(unit) {
        48..=57 => Some(u32::from(unit - 48)),
        97..=102 => Some(u32::from(lower(unit) - 97) + 10),
        _ => None,
    }
}
fn parse_hex(units: &[u16], fallback: u32) -> u32 {
    // MSVC stoul(base=16) accepts ASCII space/sign/optional 0x prefix and
    // stops after the last valid digit. Overflow uses the old fallback.
    let units = units
        .iter()
        .position(|u| *u != 32 && !(9..=13).contains(u))
        .map_or(&[][..], |i| &units[i..]);
    let (negative, units) = match units.first() {
        Some(45) => (true, &units[1..]),
        Some(43) => (false, &units[1..]),
        _ => (false, units),
    };
    let units = if units.len() >= 3
        && units[0] == 48
        && lower(units[1]) == 120
        && hex_digit(units[2]).is_some()
    {
        &units[2..]
    } else {
        units
    };
    let mut value = 0u32;
    let mut digits = 0;
    for digit in units.iter().copied().map_while(hex_digit) {
        let Some(next) = value.checked_mul(16).and_then(|v| v.checked_add(digit)) else {
            return fallback;
        };
        value = next;
        digits += 1;
    }
    if digits == 0 {
        fallback
    } else if negative {
        value.wrapping_neg()
    } else {
        value
    }
}
fn split_legacy(units: &[u16], delimiter: u16) -> Vec<&[u16]> {
    // regex_token_iterator(-1) includes leading/interior empty segments but
    // omits a final empty segment following a delimiter.
    let mut parts = units.split(|c| *c == delimiter).collect::<Vec<_>>();
    if units.last() == Some(&delimiter) {
        parts.pop();
    }
    parts
}
fn strip_options(first: &[u16]) -> Vec<u16> {
    let mut parts = first.split(|c| *c == u16::from(b':'));
    let mut out = parts.next().unwrap_or_default().to_vec();
    for part in parts {
        // Legacy :[^:]*[^a-f0-9:]+[^:]* removes the complete nonhex segment.
        if part.iter().all(|c| hex_digit(*c).is_some()) {
            out.push(u16::from(b':'));
            out.extend_from_slice(part);
        }
    }
    out
}
fn mapping(face: &[u16]) -> FontMapping {
    let parts = split_legacy(face, u16::from(b':'));
    let (family, first, last) = match parts.as_slice() {
        [family, first, last] => (*family, parse_hex(first, 0), parse_hex(last, MAX_SCALAR)),
        [family, first] => (*family, parse_hex(first, 0), MAX_SCALAR),
        [family] => (*family, 0, MAX_SCALAR),
        _ => (&[][..], 0, MAX_SCALAR),
    };
    FontMapping {
        family: family.to_vec(),
        first,
        last,
    }
}
pub(super) fn parse_font(face: &[u16]) -> FontDefinition {
    let weight = last_option(face, WEIGHTS, DWRITE_FONT_WEIGHT_NORMAL).0;
    let style = last_option(face, STYLES, DWRITE_FONT_STYLE_NORMAL).0;
    let stretch = last_option(face, STRETCHES, DWRITE_FONT_STRETCH_NORMAL).0;
    let fonts = split_legacy(face, u16::from(b','));
    let mappings = fonts
        .iter()
        .enumerate()
        .map(|(index, font)| {
            if index == 0 {
                mapping(&strip_options(font))
            } else {
                mapping(font)
            }
        })
        .collect();
    FontDefinition {
        weight,
        style,
        stretch,
        mappings,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn parse(value: &str) -> FontDefinition {
        parse_font(&value.encode_utf16().collect::<Vec<_>>())
    }
    #[test]
    fn legacy_options_and_ranges() {
        let f = parse(
            "Microsoft YaHei:BOLD:Italic:condensed:4e00:9fff, Segoe UI Emoji:1f000:1ffff,Malgun Gothic",
        );
        assert_eq!(f.weight, DWRITE_FONT_WEIGHT_BOLD.0);
        assert_eq!(f.style, DWRITE_FONT_STYLE_ITALIC.0);
        assert_eq!(f.stretch, DWRITE_FONT_STRETCH_CONDENSED.0);
        assert_eq!(
            f.mappings[0].family,
            "Microsoft YaHei".encode_utf16().collect::<Vec<_>>()
        );
        assert_eq!((f.mappings[0].first, f.mappings[0].last), (0x4e00, 0x9fff));
        assert_eq!(
            (f.mappings[1].first, f.mappings[1].last),
            (0x1f000, 0x1ffff)
        );
        assert_eq!((f.mappings[2].first, f.mappings[2].last), (0, MAX_SCALAR));
    }
    #[test]
    fn last_match_empty_range_and_partial_hex() {
        let f = parse("A:bold:light:normal_stretch,B::ff,C: 0x10junk,D:100000000");
        assert_eq!(f.weight, DWRITE_FONT_WEIGHT_LIGHT.0);
        assert_eq!(f.stretch, DWRITE_FONT_STRETCH_NORMAL.0);
        assert_eq!((f.mappings[1].first, f.mappings[1].last), (0, 255));
        assert_eq!(f.mappings[2].first, 16);
        assert_eq!(f.mappings[3].first, 0);
    }
}
