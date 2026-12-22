use fluent_bundle::{FluentArgs, FluentResource, concurrent::FluentBundle};
use std::{borrow::Cow, sync::OnceLock};
use unic_langid::LanguageIdentifier;
use weasel_config::UiLanguage;

type Bundle = FluentBundle<FluentResource>;

fn catalog(language: UiLanguage) -> (&'static str, &'static str) {
    match language {
        UiLanguage::English => (language.locale_tag(), include_str!("../locales/en-US.ftl")),
        UiLanguage::SimplifiedChinese => (
            language.locale_tag(),
            include_str!("../locales/zh-Hans.ftl"),
        ),
        UiLanguage::TraditionalChinese => (
            language.locale_tag(),
            include_str!("../locales/zh-Hant.ftl"),
        ),
        UiLanguage::Japanese => (language.locale_tag(), include_str!("../locales/ja-JP.ftl")),
        UiLanguage::Korean => (language.locale_tag(), include_str!("../locales/ko-KR.ftl")),
    }
}

fn bundle(language: UiLanguage) -> Bundle {
    let (tag, source) = catalog(language);
    let locale: LanguageIdentifier = tag.parse().expect("valid bundled language tag");
    let resource = FluentResource::try_new(source.to_owned())
        .unwrap_or_else(|(_, errors)| panic!("invalid bundled Fluent catalog {tag}: {errors:?}"));
    let mut bundle = Bundle::new_concurrent(vec![locale]);
    // All bundled languages are left-to-right. Keep invisible isolation
    // markers out of paths and theme IDs shown in the UI.
    bundle.set_use_isolating(false);
    bundle
        .add_resource(resource)
        .expect("unique message IDs in bundled catalog");
    bundle
}

struct Localizer {
    selected: Bundle,
    fallback: Option<Bundle>,
}

impl Localizer {
    fn new(language: UiLanguage) -> Self {
        Self {
            selected: bundle(language),
            fallback: (language != UiLanguage::English).then(|| bundle(UiLanguage::English)),
        }
    }

    fn lookup<'a>(&'a self, id: &'a str, args: Option<&FluentArgs<'_>>) -> Cow<'a, str> {
        fn format<'a>(
            bundle: &'a Bundle,
            id: &str,
            args: Option<&FluentArgs<'_>>,
        ) -> Option<Cow<'a, str>> {
            let value = bundle.get_message(id)?.value()?;
            let mut errors = Vec::new();
            let result = bundle.format_pattern(value, args, &mut errors);
            if errors.is_empty() {
                Some(result)
            } else {
                eprintln!("Fluent formatting error for {id}: {errors:?}");
                None
            }
        }

        format(&self.selected, id, args)
            .or_else(|| {
                self.fallback
                    .as_ref()
                    .and_then(|fallback| format(fallback, id, args))
            })
            .unwrap_or(Cow::Borrowed(id))
    }
}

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

    fn message_ids(source: &str) -> BTreeSet<&str> {
        source
            .lines()
            .filter_map(|line| {
                let (id, _) = line.split_once(" = ")?;
                (!id.is_empty()
                    && id
                        .bytes()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-'))
                .then_some(id)
            })
            .collect()
    }

    #[test]
    fn all_catalogs_cover_the_same_messages_and_format_arguments() {
        let expected = message_ids(catalog(UiLanguage::English).1);
        let mut args = FluentArgs::new();
        args.set("name", "demo");
        args.set("count", 2);
        args.set("path", "C:\\test\\file.txt");
        args.set("error", "test error");
        args.set("current", "paper");
        args.set("pending", "dusk");
        for language in [
            UiLanguage::English,
            UiLanguage::SimplifiedChinese,
            UiLanguage::TraditionalChinese,
            UiLanguage::Japanese,
            UiLanguage::Korean,
        ] {
            let (tag, source) = catalog(language);
            assert_eq!(
                message_ids(source),
                expected,
                "{tag} has incomplete translations"
            );
            let bundle = bundle(language);
            for id in &expected {
                let pattern = bundle.get_message(id).unwrap().value().unwrap();
                let mut errors = Vec::new();
                let text = bundle.format_pattern(pattern, Some(&args), &mut errors);
                assert!(
                    errors.is_empty() && !text.is_empty(),
                    "{tag}/{id}: {errors:?}"
                );
            }
        }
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
            let (tag, _) = catalog(language);
            let bundle = bundle(language);
            for id in &ids {
                let pattern = bundle
                    .get_message(id)
                    .unwrap_or_else(|| panic!("{tag}: missing {id}"))
                    .value()
                    .unwrap();
                let mut errors = Vec::new();
                let label = bundle.format_pattern(pattern, None, &mut errors);
                assert!(
                    errors.is_empty() && !label.is_empty(),
                    "{tag}/{id}: {errors:?}"
                );
            }
        }
    }

    #[test]
    fn all_global_style_fields_and_choices_have_localized_labels() {
        use weasel_config::{StyleKind, style_fields};
        let mut ids = BTreeSet::new();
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
            let (tag, _) = catalog(language);
            let bundle = bundle(language);
            for id in &ids {
                let pattern = bundle
                    .get_message(id)
                    .unwrap_or_else(|| panic!("{tag}: missing {id}"))
                    .value()
                    .unwrap();
                let mut errors = Vec::new();
                let label = bundle.format_pattern(pattern, None, &mut errors);
                assert!(
                    errors.is_empty() && !label.is_empty(),
                    "{tag}/{id}: {errors:?}"
                );
            }
        }
    }
    #[test]
    fn english_switches_plural_and_english_is_the_catalog_fallback() {
        let english = Localizer::new(UiLanguage::English);
        let mut args = FluentArgs::new();
        args.set("count", 1);
        assert_eq!(
            english.lookup("schemes-count", Some(&args)),
            "1 scheme enabled"
        );
        let mut args = FluentArgs::new();
        args.set("count", 2);
        assert_eq!(
            english.lookup("schemes-count", Some(&args)),
            "2 schemes enabled"
        );
        let incomplete = Localizer {
            selected: Bundle::new_concurrent(vec!["zh-Hant".parse().unwrap()]),
            fallback: Some(bundle(UiLanguage::English)),
        };
        assert_eq!(incomplete.lookup("window-title", None), "Weasel Settings");
    }
}
