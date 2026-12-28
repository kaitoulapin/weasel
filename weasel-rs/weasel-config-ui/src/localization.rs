use std::sync::{OnceLock, RwLock};
use weasel_core::{
    UiLanguage,
    localization::{FluentArgs, Localizer},
};

/// Only the selected language changes. Each bundled catalog is parsed once,
/// and translations remain usable from both GPUI and background workers.
struct LocaleState {
    selected: RwLock<UiLanguage>,
    english: OnceLock<Localizer>,
    simplified: OnceLock<Localizer>,
    traditional: OnceLock<Localizer>,
    japanese: OnceLock<Localizer>,
    korean: OnceLock<Localizer>,
}

impl LocaleState {
    fn new(language: UiLanguage) -> Self {
        Self {
            selected: RwLock::new(language),
            english: OnceLock::new(),
            simplified: OnceLock::new(),
            traditional: OnceLock::new(),
            japanese: OnceLock::new(),
            korean: OnceLock::new(),
        }
    }

    fn language(&self) -> UiLanguage {
        *self.selected.read().expect("UI locale lock poisoned")
    }

    fn select(&self, language: UiLanguage) -> bool {
        let mut selected = self.selected.write().expect("UI locale lock poisoned");
        let changed = *selected != language;
        *selected = language;
        changed
    }

    fn catalog(&self) -> &Localizer {
        let language = self.language();
        let cache = match language {
            UiLanguage::English => &self.english,
            UiLanguage::SimplifiedChinese => &self.simplified,
            UiLanguage::TraditionalChinese => &self.traditional,
            UiLanguage::Japanese => &self.japanese,
            UiLanguage::Korean => &self.korean,
        };
        cache.get_or_init(|| Localizer::new(language))
    }
}

fn system() -> &'static LocaleState {
    static STATE: OnceLock<LocaleState> = OnceLock::new();
    STATE.get_or_init(|| LocaleState::new(weasel_config::ui_language()))
}

pub(crate) fn language() -> UiLanguage {
    system().language()
}

pub(crate) fn select(language: UiLanguage) -> bool {
    system().select(language)
}

pub(crate) fn tr(id: &str) -> String {
    system().catalog().lookup(id, None).into_owned()
}

pub(crate) fn tr_args(id: &'static str, args: &FluentArgs<'_>) -> String {
    system().catalog().lookup(id, Some(args)).into_owned()
}

pub(crate) fn theme_field_id(key: &str) -> String {
    format!("theme-field-{}", key.replace('_', "-"))
}

pub(crate) fn theme_system_id(token: &str) -> String {
    format!(
        "theme-system-{}",
        token
            .strip_prefix("system.")
            .unwrap_or(token)
            .replace('_', "-")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use weasel_core::UiLanguage;

    #[test]
    fn switching_locale_updates_translations_without_rebuilding_catalogs() {
        let catalog = LocaleState::new(UiLanguage::English);
        let english = catalog.catalog();
        assert_eq!(english.lookup("window-title", None), "Weasel Settings");
        for (language, title) in [
            (UiLanguage::SimplifiedChinese, "小狼毫设置"),
            (UiLanguage::TraditionalChinese, "小狼毫設定"),
            (UiLanguage::Japanese, "Weasel 設定"),
            (UiLanguage::Korean, "Weasel 설정"),
        ] {
            assert!(catalog.select(language));
            assert_eq!(catalog.language(), language);
            assert_eq!(catalog.catalog().lookup("window-title", None), title);
            assert!(!catalog.select(language));
        }
        assert!(catalog.select(UiLanguage::English));
        assert!(std::ptr::eq(catalog.catalog(), english));
    }

    #[test]
    fn all_theme_color_parameters_have_localized_labels() {
        let ids = weasel_config::color_keys()
            .map(theme_field_id)
            .chain(
                weasel_config::SYSTEM_COLORS
                    .into_iter()
                    .map(theme_system_id),
            )
            .collect::<Vec<_>>();
        assert_eq!(ids.len(), 31);
        for language in [
            UiLanguage::English,
            UiLanguage::SimplifiedChinese,
            UiLanguage::TraditionalChinese,
            UiLanguage::Japanese,
            UiLanguage::Korean,
        ] {
            let tag = language.locale_tag();
            let localizer = Localizer::new(language);
            for id in &ids {
                let label = localizer
                    .lookup_selected(id, None)
                    .unwrap_or_else(|| panic!("{tag}: missing or invalid {id}"));
                assert!(!label.is_empty(), "{tag}/{id}: empty label");
            }
        }
    }

    #[test]
    fn sidebar_brand_has_all_five_localizations() {
        for language in [
            UiLanguage::English,
            UiLanguage::SimplifiedChinese,
            UiLanguage::TraditionalChinese,
            UiLanguage::Japanese,
            UiLanguage::Korean,
        ] {
            let localizer = Localizer::new(language);
            let title = localizer.lookup_selected("brand-title", None).unwrap();
            let attribution = localizer
                .lookup_selected("brand-attribution", None)
                .unwrap();
            assert!(!title.is_empty());
            assert!(attribution.starts_with("@kaitoulapin "));
        }
    }

    #[test]
    fn input_behavior_has_all_five_localizations() {
        for language in [
            UiLanguage::English,
            UiLanguage::SimplifiedChinese,
            UiLanguage::TraditionalChinese,
            UiLanguage::Japanese,
            UiLanguage::Korean,
        ] {
            let localizer = Localizer::new(language);
            for id in [
                "page-behavior",
                "section-behavior",
                "detail-behavior",
                "behavior-global-ascii",
                "behavior-global-ascii-description",
                "behavior-global-schema",
                "behavior-global-schema-description",
                "behavior-saved",
                "behavior-not-loaded",
                "rabbit-unavailable",
                "page-experimental",
                "section-experimental",
                "detail-experimental",
                "experimental-render-backend",
                "experimental-render-description",
                "experimental-d2d",
                "experimental-vello",
                "experimental-d2d-device",
                "experimental-d2d-device-description",
                "experimental-d2d-gpu-first",
                "experimental-d2d-cpu-first",
                "experimental-gpu-backend",
                "experimental-gpu-description",
                "experimental-gpu-auto",
                "experimental-gpu-dx12",
                "experimental-gpu-vulkan",
                "experimental-saved",
                "experimental-status",
                "experimental-status-description",
                "experimental-status-unavailable",
                "experimental-status-pending",
                "experimental-status-d2d-fallback",
                "experimental-status-d2d-composition",
                "experimental-drawing-device-actual",
                "experimental-drawing-device-warp",
                "experimental-drawing-device-hardware",
                "experimental-drawing-device-software",
                "experimental-status-dx12-composition",
                "experimental-status-dx12-readback",
                "experimental-status-vulkan",
                "experimental-status-failed",
            ] {
                assert!(
                    !localizer.lookup_selected(id, None).unwrap().is_empty(),
                    "{id}"
                );
            }
        }
    }

    #[test]
    fn update_switch_has_all_five_localizations() {
        for language in [
            UiLanguage::English,
            UiLanguage::SimplifiedChinese,
            UiLanguage::TraditionalChinese,
            UiLanguage::Japanese,
            UiLanguage::Korean,
        ] {
            let localizer = Localizer::new(language);
            for id in [
                "preferences-update-checks",
                "preferences-update-description",
                "preferences-update-saved",
            ] {
                assert!(
                    localizer
                        .lookup_selected(id, None)
                        .is_some_and(|value| !value.is_empty()),
                    "{}: missing {id}",
                    language.locale_tag()
                );
            }
        }
    }

    #[test]
    fn all_global_style_fields_and_choices_have_localized_labels() {
        use weasel_config::{StyleKind, style_fields};
        let mut ids = BTreeSet::from(["rabbit-extension".to_owned()]);
        for field in style_fields() {
            ids.insert(format!(
                "style-field-{}",
                field
                    .key
                    .trim_start_matches("style/")
                    .replace(['/', '_'], "-")
            ));
            let choices = match field.kind {
                StyleKind::Boolean => &["true", "false"][..],
                StyleKind::Choice(choices) => choices,
                _ => &[],
            };
            for choice in choices {
                ids.insert(format!("style-choice-{}", choice.replace(['_', '+'], "-")));
            }
        }
        for language in [
            UiLanguage::English,
            UiLanguage::SimplifiedChinese,
            UiLanguage::TraditionalChinese,
            UiLanguage::Japanese,
            UiLanguage::Korean,
        ] {
            let tag = language.locale_tag();
            let localizer = Localizer::new(language);
            for id in &ids {
                let label = localizer
                    .lookup_selected(id, None)
                    .unwrap_or_else(|| panic!("{tag}: missing or invalid {id}"));
                assert!(!label.is_empty(), "{tag}/{id}: empty label");
            }
        }
    }
}
