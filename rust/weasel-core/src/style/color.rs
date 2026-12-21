#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorFormat {
    Abgr,
    Argb,
    Rgba,
}

impl ColorFormat {
    pub(crate) fn from_config(value: Option<&[u8]>) -> Self {
        match value {
            Some(b"argb") => Self::Argb,
            Some(b"rgba") => Self::Rgba,
            _ => Self::Abgr,
        }
    }
}

/// Parses the legacy hex/decimal spellings and returns packed ABGR.
pub fn parse_color(text: &[u8], format: ColorFormat) -> Option<u32> {
    let hex = text
        .strip_prefix(b"#")
        .or_else(|| text.strip_prefix(b"0x"))
        .or_else(|| text.strip_prefix(b"0X"));
    let (value, has_alpha) = if let Some(digits) = hex {
        if !matches!(digits.len(), 3 | 4 | 6 | 8) {
            return None;
        }
        let short = digits.len() <= 4;
        let mut value = 0u32;
        for &digit in digits {
            let digit = char::from(digit).to_digit(16)?;
            value = if short {
                (value << 8) | (digit * 17)
            } else {
                (value << 4) | digit
            };
        }
        (value, matches!(digits.len(), 4 | 8))
    } else {
        if text.is_empty() || text.len() > 10 || !text.iter().all(u8::is_ascii_digit) {
            return None;
        }
        let value = std::str::from_utf8(text).ok()?.parse::<u32>().ok()?;
        (value, value > 0xff_ffff)
    };
    let value = if has_alpha {
        value
    } else if format == ColorFormat::Rgba {
        (value << 8) | 0xff
    } else {
        value | 0xff00_0000
    };
    Some(match format {
        ColorFormat::Abgr => value,
        ColorFormat::Argb => value & 0xff00_ff00 | (value & 0xff) << 16 | (value >> 16) & 0xff,
        ColorFormat::Rgba => value.swap_bytes(),
    })
}

/// Matches the historical alpha blend used for fallback labels. Keep the
/// channel order and truncating casts; changing rounding changes theme output.
pub(crate) fn blend_colors(fg: u32, bg: u32) -> u32 {
    let [fr, fg, fb, fa] = fg.to_le_bytes();
    let [br, bg, bb, ba] = bg.to_le_bytes();
    let fa = f32::from(fa) / 255.0;
    let ba = f32::from(ba) / 255.0;
    let alpha = fa + (1.0 - fa) * ba;
    if alpha <= 1e-6 {
        return u32::from_le_bytes([br, bg, bb, (ba * 255.0) as u8]);
    }
    let mix = |f: u8, b: u8| ((f32::from(f) * fa + f32::from(b) * ba * (1.0 - fa)) / alpha) as u8;
    u32::from_le_bytes([mix(fr, br), mix(fg, bg), mix(fb, bb), (alpha * 255.0) as u8])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_spellings_and_channel_order() {
        for (text, fmt, expected) in [
            ("#123", ColorFormat::Abgr, 0xff11_2233),
            ("#112233", ColorFormat::Argb, 0xff33_2211),
            ("0X123", ColorFormat::Rgba, 0xff33_2211),
            ("#1234", ColorFormat::Argb, 0x1144_3322),
            ("#1234", ColorFormat::Rgba, 0x4433_2211),
            ("0x00000000", ColorFormat::Abgr, 0),
            ("0000000000", ColorFormat::Abgr, 0xff00_0000),
            ("4294967295", ColorFormat::Abgr, u32::MAX),
        ] {
            assert_eq!(parse_color(text.as_bytes(), fmt), Some(expected), "{text}");
        }
        for text in [
            "",
            "0x",
            "#12",
            " #fff",
            "#ggg",
            "+8",
            "4294967296",
            "00000000000",
        ] {
            assert_eq!(
                parse_color(text.as_bytes(), ColorFormat::Abgr),
                None,
                "{text}"
            );
        }
    }
}
