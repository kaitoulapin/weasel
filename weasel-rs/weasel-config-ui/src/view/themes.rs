use super::{
    Settings,
    controls::{button_content, window_button_content},
};
use crate::{
    appearance::Palette,
    fluent_components::{ButtonStyle, card, empty, fluent_icon, label},
    localization::tr,
};
use gpui::{AnyElement, Context, ElementId, Window, div, prelude::*, px};
use weasel_config::ThemeSlot;

pub(super) fn slot_glyph(slot: ThemeSlot) -> &'static str {
    match slot {
        ThemeSlot::Light => "\u{e706}",
        ThemeSlot::Dark => "\u{e708}",
    }
}

impl Settings {
    pub(crate) fn theme_editor_closed(&mut self, cx: &mut Context<Self>) {
        self.editor_open = false;
        cx.notify();
    }

    fn open_theme_editor(
        &mut self,
        id: String,
        name: String,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.editor_open {
            return;
        }
        let owner = match crate::preview::hwnd(window) {
            Ok(owner) => owner,
            Err(error) => {
                self.report = Some(Err(error));
                cx.notify();
                return;
            }
        };
        self.editor_open = true;
        let parent = cx.weak_entity();
        let parent_for_window = parent.clone();
        let options = gpui::WindowOptions {
            window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::centered(
                None,
                gpui::size(px(840.), px(640.)),
                cx,
            ))),
            window_min_size: Some(gpui::size(px(780.), px(540.))),
            titlebar: Some(gpui::TitlebarOptions {
                title: Some(tr("theme-edit-title").into()),
                ..Default::default()
            }),
            is_minimizable: false,
            ..Default::default()
        };
        let task = cx.open_window(options, move |window, cx| {
            cx.new(|cx| {
                crate::theme_editor::ThemeEditor::new(
                    parent_for_window,
                    owner,
                    id,
                    name,
                    window,
                    cx,
                )
            })
        });
        cx.spawn(async move |_, cx| {
            if let Err(error) = task.await {
                let _ = parent.update(cx, |state, cx| {
                    state.editor_open = false;
                    state.report = Some(Err(error.to_string()));
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }

    pub(super) fn theme_edit_button(
        &self,
        id: impl Into<ElementId>,
        theme: Option<&(String, String)>,
        p: &Palette,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let accessible_label = theme.map_or_else(
            || tr("theme-edit-title"),
            |(_, name)| localized!("theme-edit-preset", "name" => name.as_str()),
        );
        let target = theme.cloned();
        window_button_content(
            id,
            accessible_label.into(),
            fluent_icon("\u{e70f}").flex().justify_center(),
            ButtonStyle {
                enabled: target.is_some() && !self.busy && !self.editor_open,
                primary: false,
            },
            p,
            move |state, window, cx| {
                if let Some((id, name)) = &target {
                    state.open_theme_editor(id.clone(), name.clone(), window, cx);
                }
            },
            cx,
        )
    }

    pub(super) fn theme_page(&self, p: &Palette, cx: &Context<Self>) -> AnyElement {
        let Some(themes) = &self.themes else {
            return empty(tr("theme-not-loaded"), p).into_any_element();
        };
        let mut body = div().flex().flex_col().gap_2();
        if themes.available.is_empty() {
            body = body.child(empty(tr("theme-empty"), p));
        }
        for (i, theme) in themes.available.iter().enumerate() {
            let (id, name) = theme;
            let mut row = card(p).child(label(name.clone(), id.clone(), p));
            for slot in [ThemeSlot::Light, ThemeSlot::Dark] {
                let selected = self
                    .theme_draft
                    .get(slot)
                    .or_else(|| self.current_theme(slot))
                    == Some(id.as_str());
                let key = id.clone();
                row = row.child(button_content(
                    (
                        match slot {
                            ThemeSlot::Light => "choose-light-theme",
                            ThemeSlot::Dark => "choose-dark-theme",
                        },
                        i,
                    ),
                    match slot {
                        ThemeSlot::Light => {
                            localized!("select-light-theme", "name" => name.as_str())
                        }
                        ThemeSlot::Dark => localized!("select-dark-theme", "name" => name.as_str()),
                    }
                    .into(),
                    fluent_icon(slot_glyph(slot)).flex().justify_center(),
                    ButtonStyle {
                        enabled: !self.busy,
                        primary: selected,
                    },
                    p,
                    move |state, cx| {
                        let current = state.current_theme(slot).map(str::to_owned);
                        state.theme_draft.choose(slot, &key, current.as_deref());
                        cx.notify();
                    },
                    cx,
                ));
            }
            row = row.child(self.theme_edit_button(("edit-theme", i), Some(theme), p, cx));
            body = body.child(row);
        }
        body.into_any_element()
    }
}
