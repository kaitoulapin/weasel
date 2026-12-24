use crate::UiLanguage;
pub use fluent_bundle::FluentArgs;
use fluent_bundle::{FluentResource, concurrent::FluentBundle};
use std::borrow::Cow;
use unic_langid::LanguageIdentifier;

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

/// A thread-safe, explicitly selected catalog with English fallback.
pub struct Localizer {
    selected: Bundle,
    fallback: Option<Bundle>,
}

impl Localizer {
    /// Load the selected catalog and its English fallback.
    pub fn new(language: UiLanguage) -> Self {
        Self {
            selected: bundle(language),
            fallback: (language != UiLanguage::English).then(|| bundle(UiLanguage::English)),
        }
    }

    /// Format the selected message, without hiding missing or invalid translations.
    pub fn lookup_selected<'a>(
        &'a self,
        id: &str,
        args: Option<&FluentArgs<'_>>,
    ) -> Option<Cow<'a, str>> {
        Self::format(&self.selected, id, args)
    }

    /// Format the selected message, falling back to English and then the ID.
    pub fn lookup<'a>(&'a self, id: &'a str, args: Option<&FluentArgs<'_>>) -> Cow<'a, str> {
        self.lookup_selected(id, args)
            .or_else(|| {
                self.fallback
                    .as_ref()
                    .and_then(|fallback| Self::format(fallback, id, args))
            })
            .unwrap_or(Cow::Borrowed(id))
    }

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
