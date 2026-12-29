//! Maintenance-page controls for preferences owned by the current user.

use super::{
    Settings, Update,
    controls::{button, file_button},
};
use crate::{
    appearance::Palette,
    fluent_components::{
        ButtonStyle, card,
        dropdown::{Choice, Dropdown, KeyAction, PopupOptions, TriggerOptions},
        fluent_icon,
        toggle::{ToggleVisual, fluent_toggle},
    },
    localization::tr,
};
use gpui::{Context, FontWeight, Window, div, prelude::*, px};
use std::path::PathBuf;
use weasel_config::{UiLanguage, preferences};

const LANGUAGES: [Option<UiLanguage>; 6] = [
    None,
    Some(UiLanguage::English),
    Some(UiLanguage::SimplifiedChinese),
    Some(UiLanguage::TraditionalChinese),
    Some(UiLanguage::Japanese),
    Some(UiLanguage::Korean),
];

fn language_label(language: Option<UiLanguage>) -> String {
    match language {
        None => tr("preferences-language-system"),
        Some(UiLanguage::English) => "English".into(),
        Some(UiLanguage::SimplifiedChinese) => "简体中文".into(),
        Some(UiLanguage::TraditionalChinese) => "繁體中文".into(),
        Some(UiLanguage::Japanese) => "日本語".into(),
        Some(UiLanguage::Korean) => "한국어".into(),
    }
}

pub(super) struct PreferenceSnapshot {
    pub(super) directory: PathBuf,
    pub(super) language: Option<UiLanguage>,
    pub(super) effective_language: UiLanguage,
    pub(super) update_checks: bool,
}

impl PreferenceSnapshot {
    pub(super) fn read() -> weasel_config::Result<Self> {
        Ok(Self {
            directory: preferences::user_dir()?,
            language: preferences::display_language()?,
            effective_language: weasel_config::ui_language(),
            update_checks: preferences::automatic_update_checks()?,
        })
    }
}

#[derive(Default)]
pub(super) struct PreferenceState {
    pub(super) snapshot: Option<PreferenceSnapshot>,
    dropdown: Dropdown,
}

impl Settings {
    fn has_profile_drafts(&self) -> bool {
        self.schemes
            .as_ref()
            .is_some_and(|s| self.draft != s.enabled)
            || self.theme_draft.is_dirty()
    }

    fn can_change_directory(&self) -> bool {
        !self.busy && !self.editor_open && !self.has_profile_drafts()
    }

    pub(super) fn directory_changed(&mut self, path: PathBuf) {
        if let Some(snapshot) = &mut self.preferences.snapshot
            && snapshot.directory != path
        {
            snapshot.directory = path;
            // Lists and drafts are tied to the old user directory.
            self.schemes = None;
            self.expanded_scheme = None;
            self.draft.clear();
            self.themes = None;
            self.theme_draft = Default::default();
            self.dictionaries = None;
            self.behavior = None;
        }
        self.report = Some(Ok(tr("preferences-directory-saved")));
    }

    pub(super) fn language_changed(
        &mut self,
        preference: Option<UiLanguage>,
        effective: UiLanguage,
        cx: &mut Context<Self>,
    ) {
        if let Some(snapshot) = &mut self.preferences.snapshot {
            snapshot.language = preference;
            snapshot.effective_language = effective;
        }
        self.preferences.dropdown.close();
        if crate::localization::select(effective) {
            cx.refresh_windows();
        }
        self.report = Some(Ok(tr("preferences-language-saved")));
    }

    pub(super) fn update_checks_changed(&mut self, enabled: bool) {
        if let Some(snapshot) = &mut self.preferences.snapshot {
            snapshot.update_checks = enabled;
        }
        self.report = Some(Ok(tr("preferences-update-saved")));
    }

    fn toggle_update_checks(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(snapshot) = &self.preferences.snapshot else {
            return;
        };
        let enabled = !snapshot.update_checks;
        self.run(cx, move |_| {
            preferences::set_automatic_update_checks(enabled)?;
            Ok(Update::AutomaticUpdateChecks(enabled))
        });
    }

    fn choose_user_directory(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !self.can_change_directory() {
            return;
        }
        let mut dialog = rfd::AsyncFileDialog::new()
            .set_parent(window)
            .set_title(tr("preferences-directory-picker"));
        if let Some(snapshot) = &self.preferences.snapshot {
            dialog = dialog.set_directory(&snapshot.directory);
        }
        self.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let selected = dialog.pick_folder().await;
            let _ = this.update(cx, |state, cx| {
                state.busy = false;
                if let Some(folder) = selected {
                    let path = folder.path().to_owned();
                    if state
                        .preferences
                        .snapshot
                        .as_ref()
                        .is_none_or(|snapshot| snapshot.directory != path)
                    {
                        state.run(cx, move |_| {
                            preferences::set_user_dir(&path)?;
                            Ok(Update::UserDirectory(path))
                        });
                    }
                }
                state.finish_pending_page(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn reset_user_directory(&mut self, cx: &mut Context<Self>) {
        if self.can_change_directory() {
            self.run(cx, |_| {
                preferences::reset_user_dir()?;
                Ok(Update::UserDirectory(preferences::user_dir()?))
            });
        }
    }

    fn choose_display_language(&mut self, language: Option<UiLanguage>, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if self
            .preferences
            .snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.language == language)
        {
            self.preferences.dropdown.close();
            cx.notify();
            return;
        }
        self.run(cx, move |_| {
            preferences::set_display_language(language)?;
            Ok(Update::DisplayLanguage {
                preference: language,
                effective: weasel_config::ui_language(),
            })
        });
    }

    fn language_trigger(
        &self,
        current: Option<UiLanguage>,
        p: &Palette,
        cx: &Context<Self>,
    ) -> gpui::Div {
        self.preferences.dropdown.trigger(
            TriggerOptions {
                id: "preferences-language-expand",
                title: tr("preferences-language"),
                value: language_label(current),
                width: px(184.),
                enabled: !self.busy,
            },
            p,
            Self::toggle_language_popup,
            cx,
        )
    }

    fn toggle_language_popup(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(snapshot) = &self.preferences.snapshot else {
            return;
        };
        let selected = LANGUAGES
            .iter()
            .position(|value| *value == snapshot.language);
        self.preferences.dropdown.toggle(selected);
        cx.notify();
    }

    pub(super) fn close_language_popup(&mut self, cx: &mut Context<Self>) {
        if self.preferences.dropdown.close() {
            cx.notify();
        }
    }

    pub(super) fn language_popup_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        match self.preferences.dropdown.key(key, LANGUAGES.len()) {
            KeyAction::Ignored => false,
            KeyAction::Tab => {
                cx.notify();
                false
            }
            KeyAction::Changed => {
                cx.notify();
                true
            }
            KeyAction::Selected(index) => {
                self.choose_display_language(LANGUAGES[index], cx);
                true
            }
        }
    }

    pub(super) fn language_popup(
        &self,
        p: &Palette,
        cx: &Context<Self>,
    ) -> Option<gpui::AnyElement> {
        if self.page != super::Page::Maintenance
            || self.busy
            || !self.preferences.dropdown.is_open()
        {
            return None;
        }
        let prefs = self.preferences.snapshot.as_ref()?;
        self.preferences.dropdown.popup(
            PopupOptions {
                id: "preferences-language-popup",
                choices: LANGUAGES
                    .into_iter()
                    .map(|value| Choice {
                        label: language_label(value),
                        detail: None,
                    })
                    .collect(),
                selected: LANGUAGES.iter().position(|value| *value == prefs.language),
            },
            p,
            |state, index, cx| {
                state.close_language_popup(cx);
                state.choose_display_language(LANGUAGES[index], cx);
            },
            Self::close_language_popup,
            cx,
        )
    }

    pub(super) fn preferences_section(&self, p: &Palette, cx: &Context<Self>) -> gpui::Div {
        let mut content = div().flex().flex_col().gap_1().child(
            div()
                .mt_4()
                .mb_2()
                .font_weight(FontWeight::SEMIBOLD)
                .child(tr("section-preferences")),
        );
        let Some(prefs) = self.preferences.snapshot.as_ref() else {
            return content.child(
                card(p)
                    .child(
                        div()
                            .flex_1()
                            .text_color(p.muted)
                            .child(tr("preferences-not-loaded")),
                    )
                    .child(button(
                        "preferences-refresh",
                        tr("refresh"),
                        ButtonStyle {
                            enabled: !self.busy,
                            primary: false,
                        },
                        p,
                        |state, cx| state.refresh(cx),
                        cx,
                    )),
            );
        };
        let allow_directory = self.can_change_directory();
        let has_drafts = self.has_profile_drafts();
        let directory = card(p)
            .flex_col()
            .items_stretch()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(fluent_icon("\u{e77b}"))
                    .child(div().flex_1().min_w_0().child(tr("preferences-directory")))
                    .child(file_button(
                        "preferences-directory-change",
                        tr("preferences-change"),
                        ButtonStyle {
                            enabled: allow_directory,
                            primary: false,
                        },
                        p,
                        |state, window, cx| state.choose_user_directory(window, cx),
                        cx,
                    ))
                    .child(button(
                        "preferences-directory-reset",
                        tr("preferences-default"),
                        ButtonStyle {
                            enabled: allow_directory,
                            primary: false,
                        },
                        p,
                        |state, cx| state.reset_user_directory(cx),
                        cx,
                    )),
            )
            .child(
                div()
                    .pl(px(32.))
                    .min_w_0()
                    .whitespace_normal()
                    .child(prefs.directory.display().to_string()),
            )
            .child(
                div()
                    .pl(px(32.))
                    .text_sm()
                    .text_color(p.muted)
                    .whitespace_normal()
                    .child(tr("preferences-directory-description")),
            )
            .when(has_drafts, |el| {
                el.child(
                    div()
                        .pl(px(32.))
                        .text_sm()
                        .text_color(p.muted)
                        .whitespace_normal()
                        .child(tr("preferences-directory-drafts")),
                )
            });
        content = content.child(directory);
        let language = card(p)
            .child(fluent_icon("\u{e774}"))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(tr("preferences-language"))
                    .child(
                        div()
                            .text_sm()
                            .text_color(p.muted)
                            .whitespace_normal()
                            .child(tr("preferences-language-description")),
                    ),
            )
            .child(self.language_trigger(prefs.language, p, cx));
        let automatic_updates = card(p)
            .child(fluent_icon("\u{e777}"))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(tr("preferences-update-checks"))
                    .child(
                        div()
                            .text_sm()
                            .text_color(p.muted)
                            .whitespace_normal()
                            .child(tr("preferences-update-description")),
                    ),
            )
            .child(fluent_toggle(
                "preferences-update-checks",
                ToggleVisual {
                    label: tr("preferences-update-checks"),
                    status: tr(if prefs.update_checks {
                        "style-choice-true"
                    } else {
                        "style-choice-false"
                    }),
                    checked: Some(prefs.update_checks),
                    enabled: !self.busy,
                },
                p,
                Self::toggle_update_checks,
                cx,
            ));
        content.child(language).child(automatic_updates)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn supports_the_system_and_all_five_languages() {
        assert_eq!(LANGUAGES[0], None);
        assert_eq!(
            LANGUAGES[1..]
                .iter()
                .copied()
                .flatten()
                .map(UiLanguage::locale_tag)
                .collect::<Vec<_>>(),
            ["en-US", "zh-Hans", "zh-Hant", "ja-JP", "ko-KR"]
        );
        assert!(
            LANGUAGES
                .into_iter()
                .all(|language| !language_label(language).is_empty())
        );
    }
}
