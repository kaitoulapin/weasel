use crate::{UiLanguage, resolve_ui_language};

include!(concat!(env!("OUT_DIR"), "/native_texts.rs"));

/// Resolve the registry preference and system language at initialization.
///
/// # Safety
/// A non-null preference must point to three readable UTF-16 units.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_native_language(preference: *const u16, windows: u16) -> u16 {
    let preference = if preference.is_null() {
        None
    } else {
        // SAFETY: a non-null preference points to three readable UTF-16 units.
        match unsafe { std::slice::from_raw_parts(preference, 3) } {
            [99, 104, 115] => Some("chs"),
            [99, 104, 116] => Some("cht"),
            [101, 110, 103] => Some("eng"),
            [106, 112, 110] => Some("jpn"),
            [107, 111, 114] => Some("kor"),
            _ => None,
        }
    };
    match resolve_ui_language(preference, windows) {
        UiLanguage::English => 0x0409,
        UiLanguage::SimplifiedChinese => 0x0804,
        UiLanguage::TraditionalChinese => 0x0404,
        UiLanguage::Japanese => 0x0411,
        UiLanguage::Korean => 0x0412,
    }
}

/// Static catalog shared with the C++ resource consumers.
pub fn native_text(language: UiLanguage, message: NativeMessage) -> &'static [u16] {
    let text = NATIVE_TEXTS[language_index(language)][message as usize];
    text.strip_suffix(&[0]).expect("generated NUL terminator")
}

fn language_index(language: UiLanguage) -> usize {
    match language {
        UiLanguage::English => 0,
        UiLanguage::SimplifiedChinese => 1,
        UiLanguage::TraditionalChinese => 2,
        UiLanguage::Japanese => 3,
        UiLanguage::Korean => 4,
    }
}

/// Immutable NUL-terminated UTF-16 storage for the module lifetime.
/// No parsing, allocation, synchronization or OS calls.
#[unsafe(no_mangle)]
pub extern "C" fn weasel_native_text(language: u16, key: u32) -> *const u16 {
    let index = language_index(resolve_ui_language(None, language));
    NATIVE_TEXTS[index]
        .get(key as usize)
        .copied()
        .unwrap_or(&[0])
        .as_ptr()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_storage_is_complete_and_stable() {
        for (lang, catalog) in [0x0409, 0x0804, 0x0404, 0x0411, 0x0412]
            .into_iter()
            .zip(NATIVE_TEXTS)
        {
            for (id, text) in catalog.iter().enumerate() {
                assert!(text.len() > 1);
                assert_eq!(text.last(), Some(&0));
                assert!(!text[..text.len() - 1].contains(&0));
                assert_eq!(weasel_native_text(lang, id as u32), text.as_ptr());
            }
        }
        assert_eq!(weasel_native_text(0x040c, 0), weasel_native_text(0x0409, 0));
    }
}
