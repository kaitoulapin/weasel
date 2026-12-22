//! Maintenance-page controls for preferences owned by the current user.

use super::{
    ButtonStyle, Settings, Update, button, card, file_button, fluent_icon, selection_indicator,
};
use crate::{appearance::Palette, localization::tr};
use gpui::{
    Anchor, Bounds, Context, FontWeight, Pixels, Window, anchored, canvas, deferred, div, point,
    prelude::*, px,
};
use std::{cell::Cell, path::PathBuf, rc::Rc};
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
}

impl PreferenceSnapshot {
    pub(super) fn read() -> weasel_config::Result<Self> {
        Ok(Self {
            directory: preferences::user_dir()?,
            language: preferences::display_language()?,
        })
    }
}

#[derive(Default)]
pub(super) struct PreferenceState {
    pub(super) snapshot: Option<PreferenceSnapshot>,
    expanded: bool,
    highlight: usize,
    trigger_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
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
        if let Some(snapshot) = &mut self.preferences.snapshot {
            if snapshot.directory != path {
                snapshot.directory = path;
                // Lists and drafts are tied to the old user directory.
                self.schemes = None;
                self.expanded_scheme = None;
                self.draft.clear();
                self.themes = None;
                self.theme_draft = Default::default();
                self.dictionaries = None;
            }
        }
        self.report = Some(Ok(tr("preferences-directory-saved")));
    }

    pub(super) fn language_changed(&mut self, language: Option<UiLanguage>) {
        if let Some(snapshot) = &mut self.preferences.snapshot {
            snapshot.language = language;
        }
        self.preferences.expanded = false;
        self.report = Some(Ok(tr("preferences-language-saved")));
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
            self.preferences.expanded = false;
            cx.notify();
            return;
        }
        self.run(cx, move |_| {
            preferences::set_display_language(language)?;
            Ok(Update::DisplayLanguage(language))
        });
    }

    fn language_trigger(
        &self,
        current: Option<UiLanguage>,
        p: &Palette,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let measured = self.preferences.trigger_bounds.clone();
        let title = language_label(current);
        let expanded = self.preferences.expanded;
        div()
            .relative()
            .flex_none()
            .w(px(184.))
            .child(
                div()
                    .id("preferences-language-expand")
                    .accessibility_id("preferences-language-expand")
                    .role(gpui::Role::Button)
                    .aria_label(format!("{}: {title}", tr("preferences-language")))
                    .aria_expanded(expanded)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .h(px(32.))
                    .px_3()
                    .rounded_md()
                    .border_1()
                    .bg(if self.busy {
                        p.disabled_fill
                    } else {
                        p.surface
                    })
                    .border_color(if self.busy {
                        p.disabled_outline
                    } else {
                        p.outline
                    })
                    .text_color(if self.busy { p.disabled_text } else { p.fg })
                    .when(!self.busy, |el| {
                        el.focusable()
                            .tab_stop(true)
                            .cursor_pointer()
                            .focus_visible(|s| s.border_color(p.accent))
                            .hover(|s| s.bg(p.hover))
                            .on_click(cx.listener(|state, _, _, cx| {
                                if state.preferences.expanded {
                                    state.close_language_popup(cx);
                                } else {
                                    state.open_language_popup(cx);
                                }
                            }))
                            .on_key_down(cx.listener(|state, event: &gpui::KeyDownEvent, _, cx| {
                                if !state.preferences.expanded
                                    && matches!(
                                        event.keystroke.key.as_str(),
                                        "enter" | "space" | "down" | "up"
                                    )
                                {
                                    state.open_language_popup(cx);
                                    cx.stop_propagation();
                                }
                            }))
                    })
                    .child(div().flex_1().min_w_0().truncate().child(title))
                    .child(fluent_icon("\u{e70d}")),
            )
            .child(
                // Measure the real trigger after layout (including scroll offsets).
                // The popup itself is drawn from the root outside the scrolling clip.
                canvas(
                    move |bounds, _, _| measured.set(Some(bounds)),
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
    }

    fn open_language_popup(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(snapshot) = &self.preferences.snapshot else {
            return;
        };
        self.preferences.highlight = LANGUAGES
            .iter()
            .position(|value| *value == snapshot.language)
            .unwrap_or(0);
        self.preferences.expanded = true;
        cx.notify();
    }

    pub(super) fn close_language_popup(&mut self, cx: &mut Context<Self>) {
        if self.preferences.expanded {
            self.preferences.expanded = false;
            cx.notify();
        }
    }

    /// The popup's keyboard cursor is separate from the saved language.
    pub(super) fn language_popup_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        if !self.preferences.expanded {
            return false;
        }
        match key {
            "escape" => self.close_language_popup(cx),
            "up" => {
                self.preferences.highlight = self.preferences.highlight.saturating_sub(1);
                cx.notify();
            }
            "down" => {
                self.preferences.highlight =
                    (self.preferences.highlight + 1).min(LANGUAGES.len() - 1);
                cx.notify();
            }
            "enter" | "space" => {
                let selected = LANGUAGES[self.preferences.highlight];
                self.close_language_popup(cx);
                self.choose_display_language(selected, cx);
            }
            "tab" => {
                self.close_language_popup(cx);
                return false;
            }
            _ => return false,
        }
        true
    }

    pub(super) fn language_popup(
        &self,
        p: &Palette,
        cx: &Context<Self>,
    ) -> Option<gpui::AnyElement> {
        if self.page != super::Page::Maintenance || self.busy || !self.preferences.expanded {
            return None;
        }
        let prefs = self.preferences.snapshot.as_ref()?;
        let target = self.preferences.trigger_bounds.get()?;
        let selected_index = LANGUAGES
            .iter()
            .position(|value| *value == prefs.language)
            .unwrap_or(0);
        let mut choices = div()
            .id("preferences-language-popup")
            .flex()
            .flex_col()
            .gap_1()
            .p_1()
            .w(target.size.width)
            .rounded_lg()
            .border_1()
            .border_color(p.outline)
            .bg(p.surface)
            .text_color(p.fg)
            .shadow_lg()
            .occlude()
            .on_mouse_down_out(cx.listener(|state, event: &gpui::MouseDownEvent, _, cx| {
                // If the button wasn't covered by the popup, it owns toggling.
                if !state
                    .preferences
                    .trigger_bounds
                    .get()
                    .is_some_and(|bounds| bounds.contains(&event.position))
                {
                    state.close_language_popup(cx);
                }
            }));
        for (index, value) in LANGUAGES.into_iter().enumerate() {
            let selected = value == prefs.language;
            let highlighted = index == self.preferences.highlight;
            let colors = p.list_card(selected);
            let title = language_label(value);
            choices = choices.child(
                div()
                    .id(("preferences-language-choice", index))
                    .role(gpui::Role::Button)
                    .aria_label(title.clone())
                    .aria_selected(selected)
                    .relative()
                    .flex()
                    .items_center()
                    .h(px(32.))
                    .pl_3()
                    .pr_2()
                    .rounded_md()
                    .bg(if highlighted && !selected {
                        colors.pointer_over
                    } else {
                        colors.background
                    })
                    .text_color(colors.foreground)
                    .when(selected, |el| {
                        el.child(selection_indicator(colors.indicator))
                    })
                    .cursor_pointer()
                    .hover(|s| s.bg(colors.pointer_over))
                    .active(|s| s.bg(colors.pressed))
                    .on_click(cx.listener(move |state, _, _, cx| {
                        state.close_language_popup(cx);
                        state.choose_display_language(value, cx);
                    }))
                    .child(div().flex_1().min_w_0().truncate().child(title)),
            );
        }
        // WinUI aligns the selected row to the collapsed control, shifting
        // the flyout within the client area when the window edge is nearby.
        let offset = px(4. + 36. * selected_index as f32);
        Some(
            deferred(
                anchored()
                    .anchor(Anchor::TopLeft)
                    .position(target.origin)
                    .offset(point(px(0.), -offset))
                    .snap_to_window_with_margin(px(8.))
                    .child(choices),
            )
            .priority(2)
            .into_any_element(),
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
        content.child(language)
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
