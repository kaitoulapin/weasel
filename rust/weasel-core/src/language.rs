/// Languages supported by Weasel applications.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiLanguage {
    English,
    SimplifiedChinese,
    TraditionalChinese,
    Japanese,
    Korean,
}

impl UiLanguage {
    /// The BCP 47 locale used by the embedded catalogs and plum-rs.
    pub fn locale_tag(self) -> &'static str {
        match self {
            Self::English => "en-US",
            Self::SimplifiedChinese => "zh-Hans",
            Self::TraditionalChinese => "zh-Hant",
            Self::Japanese => "ja-JP",
            Self::Korean => "ko-KR",
        }
    }

    /// Resolve a supported locale tag or alias.
    pub fn from_tag(tag: &str) -> Option<Self> {
        match tag.trim().replace('_', "-").to_ascii_lowercase().as_str() {
            "en" | "en-us" => Some(Self::English),
            "zh" | "zh-cn" | "zh-sg" | "zh-hans" => Some(Self::SimplifiedChinese),
            "zh-tw" | "zh-hk" | "zh-mo" | "zh-hant" => Some(Self::TraditionalChinese),
            "ja" | "ja-jp" => Some(Self::Japanese),
            "ko" | "ko-kr" => Some(Self::Korean),
            _ => None,
        }
    }
}

/// Resolve a legacy Weasel preference, then the Windows display language.
pub fn resolve_ui_language(preference: Option<&str>, windows: u16) -> UiLanguage {
    match preference {
        Some("chs") => UiLanguage::SimplifiedChinese,
        Some("cht") => UiLanguage::TraditionalChinese,
        Some("eng") => UiLanguage::English,
        Some("jpn") => UiLanguage::Japanese,
        Some("kor") => UiLanguage::Korean,
        _ => match windows {
            0x0804 | 0x1004 => UiLanguage::SimplifiedChinese, // China, Singapore
            0x0404 | 0x0c04 | 0x1404 => UiLanguage::TraditionalChinese, // Taiwan, Hong Kong, Macau
            0x0411 => UiLanguage::Japanese,
            0x0412 => UiLanguage::Korean,
            _ => UiLanguage::English,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locale_override_accepts_supported_tags() {
        for language in [
            UiLanguage::English,
            UiLanguage::SimplifiedChinese,
            UiLanguage::TraditionalChinese,
            UiLanguage::Japanese,
            UiLanguage::Korean,
        ] {
            assert_eq!(UiLanguage::from_tag(language.locale_tag()), Some(language));
        }
        assert_eq!(UiLanguage::from_tag("ja_JP"), Some(UiLanguage::Japanese));
        assert_eq!(UiLanguage::from_tag("ko"), Some(UiLanguage::Korean));
        assert_eq!(UiLanguage::from_tag("fr-FR"), None);
    }

    #[test]
    fn ui_language_preserves_legacy_preferences_and_supports_five_locales() {
        for (setting, langid, expected) in [
            (Some("chs"), 0x0409, UiLanguage::SimplifiedChinese),
            (Some("cht"), 0x0804, UiLanguage::TraditionalChinese),
            (Some("eng"), 0x0404, UiLanguage::English),
            (None, 0x0804, UiLanguage::SimplifiedChinese),
            (None, 0x1004, UiLanguage::SimplifiedChinese),
            (None, 0x0404, UiLanguage::TraditionalChinese),
            (None, 0x0c04, UiLanguage::TraditionalChinese),
            (None, 0x1404, UiLanguage::TraditionalChinese),
            (Some("jpn"), 0x0409, UiLanguage::Japanese),
            (Some("kor"), 0x0409, UiLanguage::Korean),
            (Some("eng"), 0x0411, UiLanguage::English),
            (Some("chs"), 0x0412, UiLanguage::SimplifiedChinese),
            (Some("unknown"), 0x0411, UiLanguage::Japanese),
            (None, 0x0411, UiLanguage::Japanese),
            (None, 0x0412, UiLanguage::Korean),
            (None, 0x040c, UiLanguage::English),
        ] {
            assert_eq!(resolve_ui_language(setting, langid), expected);
        }
    }
}
