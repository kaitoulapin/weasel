use std::sync::OnceLock;
use weasel_core::localization::{FluentArgs, Localizer};

fn system() -> &'static Localizer {
    static LOCALIZER: OnceLock<Localizer> = OnceLock::new();
    LOCALIZER.get_or_init(|| Localizer::new(weasel_config::ui_language()))
}

pub(crate) fn tr(id: &str) -> String {
    system().lookup(id, None).into_owned()
}

pub(crate) fn tr_args(id: &'static str, args: &FluentArgs<'_>) -> String {
    system().lookup(id, Some(args)).into_owned()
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
