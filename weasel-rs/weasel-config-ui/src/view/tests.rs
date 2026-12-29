use super::*;
use std::{ffi::OsString, sync::Arc};

#[cfg(test)]
mod icon_tests {
    use super::*;

    #[test]
    fn folder_launch_changes_visible_feedback_only_on_error_or_recovery() {
        let mut launch = FolderLaunch::default();
        assert!(launch.begin());
        assert!(!launch.begin());
        assert!(!launch.finish(Ok(())));
        assert!(launch.error.is_none());
        assert!(launch.begin());
        assert!(launch.finish(Err("Access denied".into())));
        assert_eq!(launch.error.as_deref(), Some("Access denied"));
        assert!(launch.begin());
        assert!(!launch.finish(Err("Access denied".into())));
        assert!(launch.begin());
        assert!(launch.finish(Ok(())));
        assert!(launch.error.is_none());
    }

    #[test]
    fn scheme_acquisition_refresh_preserves_unsaved_selection_and_order() {
        let previous = vec!["alpha".to_owned(), "beta".to_owned()];
        let refreshed = vec!["alpha".to_owned(), "gamma".to_owned()];
        let mut draft = previous.clone();
        update_scheme_draft(&mut draft, Some(&previous), &refreshed);
        assert_eq!(draft, refreshed);
        draft = vec!["beta".to_owned(), "alpha".to_owned()];
        update_scheme_draft(&mut draft, Some(&previous), &refreshed);
        assert_eq!(draft, ["beta", "alpha"]);
        draft.clear();
        update_scheme_draft(&mut draft, Some(&previous), &refreshed);
        assert!(draft.is_empty());
        update_scheme_draft(&mut draft, None, &refreshed);
        assert_eq!(draft, refreshed);
    }

    #[test]
    fn current_theme_editor_targets_selected_presets_and_dark_fallback() {
        let mut themes = Themes {
            available: vec![
                ("paper".into(), "Paper".into()),
                ("snow".into(), "Snow".into()),
                ("dusk".into(), "Dusk".into()),
            ],
            light: Some("paper".into()),
            dark: None,
        };
        let mut draft = ThemeDraft::default();
        let target = |draft: &ThemeDraft, themes: &Themes, slot| {
            draft.edit_target(themes, slot).map(|(id, _)| id.clone())
        };
        assert_eq!(
            target(&draft, &themes, ThemeSlot::Light).as_deref(),
            Some("paper")
        );
        assert_eq!(
            target(&draft, &themes, ThemeSlot::Dark).as_deref(),
            Some("paper")
        );
        draft.choose(ThemeSlot::Light, "snow", Some("paper"));
        assert_eq!(
            target(&draft, &themes, ThemeSlot::Light).as_deref(),
            Some("snow")
        );
        assert_eq!(
            target(&draft, &themes, ThemeSlot::Dark).as_deref(),
            Some("snow")
        );
        themes.dark = Some("dusk".into());
        assert_eq!(
            target(&draft, &themes, ThemeSlot::Dark).as_deref(),
            Some("dusk")
        );
        draft.choose(ThemeSlot::Dark, "paper", Some("dusk"));
        assert_eq!(
            target(&draft, &themes, ThemeSlot::Dark).as_deref(),
            Some("paper")
        );
        themes.available.retain(|(id, _)| id != "paper");
        assert!(target(&draft, &themes, ThemeSlot::Dark).is_none());
    }

    #[test]
    fn choosing_and_undoing_either_theme_preserves_the_other_draft() {
        let mut draft = ThemeDraft::default();
        assert!(!draft.is_dirty());
        draft.choose(ThemeSlot::Light, "paper", Some("paper"));
        assert!(!draft.is_dirty());
        draft.choose(ThemeSlot::Light, "snow", Some("paper"));
        draft.choose(ThemeSlot::Dark, "dusk", None);
        assert_eq!(draft.get(ThemeSlot::Light), Some("snow"));
        assert_eq!(draft.get(ThemeSlot::Dark), Some("dusk"));
        draft.choose(ThemeSlot::Light, "paper", Some("paper"));
        assert_eq!(draft.get(ThemeSlot::Light), None);
        assert_eq!(draft.get(ThemeSlot::Dark), Some("dusk"));
        assert!(draft.is_dirty());
        draft.choose(ThemeSlot::Dark, "dusk", Some("dusk"));
        assert!(!draft.is_dirty());
    }

    #[test]
    fn navigation_uses_color_images_unless_high_contrast_is_enabled() {
        let renderer = gpui::SvgRenderer::new(Arc::new(()));
        for page in [
            Page::Maintenance,
            Page::Schemes,
            Page::Behavior,
            Page::Themes,
            Page::Dictionaries,
            #[cfg(feature = "vello")]
            Page::Experimental,
        ] {
            assert!(page.navigation_image(true).is_none());
            let image = page.navigation_image(false).unwrap();
            let rendered = image.to_image_data(renderer.clone()).unwrap();
            let colors: std::collections::HashSet<_> = rendered
                .as_bytes(0)
                .unwrap()
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|pixel| pixel[3] >= 230 && (pixel[0] != pixel[1] || pixel[1] != pixel[2]))
                .collect();
            assert!(colors.len() >= 4, "missing SVG colors for {}", page.title());
        }
    }
}

#[cfg(test)]
#[test]
fn all_settings_pages_have_independent_scrollbars() {
    let scrollbars = PageScrollbars::default();
    let pages = [
        Page::Maintenance,
        Page::Schemes,
        Page::Themes,
        Page::Dictionaries,
        Page::Behavior,
        #[cfg(feature = "vello")]
        Page::Experimental,
    ];
    for (index, page) in pages.iter().enumerate() {
        let scrollbar = scrollbars.get(*page);
        for other in &pages[..index] {
            assert!(!std::ptr::eq(scrollbar, scrollbars.get(*other)));
        }
    }
}

#[cfg(test)]
#[test]
fn launch_links_select_all_settings_pages() {
    let page = |args: &[&str]| Page::from_launch_args(args.iter().map(OsString::from));
    assert_eq!(page(&[]), None);
    for (name, expected) in [
        ("maintenance", Page::Maintenance),
        ("schemes", Page::Schemes),
        ("themes", Page::Themes),
        ("dictionaries", Page::Dictionaries),
        ("behavior", Page::Behavior),
        #[cfg(feature = "vello")]
        ("experimental", Page::Experimental),
    ] {
        assert_eq!(page(&["--page", name]), Some(expected));
    }
    assert_eq!(page(&["--page"]), None);
    assert_eq!(page(&["--page", "unknown"]), None);
    #[cfg(not(feature = "vello"))]
    assert_eq!(page(&["--page", "experimental"]), None);
    assert_eq!(page(&["--page", "dictionaries", "extra"]), None);
}
