use super::{
    Settings, Update,
    controls::{button, button_content},
};
use crate::{
    appearance::Palette,
    fluent_components::{ButtonStyle, card, empty, fluent_icon, label},
    localization::tr,
};
use gpui::{AnyElement, Context, div, prelude::*, px};

impl Settings {
    pub(super) fn scheme_page(&self, p: &Palette, cx: &Context<Self>) -> AnyElement {
        let mut list = div().flex().flex_col().gap_2().child(
            card(p)
                .child(fluent_icon("\u{e896}"))
                .child(label(
                    tr("schemes-acquisition-title"),
                    tr("schemes-acquisition-description"),
                    p,
                ))
                .child(button(
                    "get-more-schemes",
                    tr("schemes-acquisition-button"),
                    ButtonStyle {
                        enabled: !self.busy,
                        primary: false,
                    },
                    p,
                    |state, cx| {
                        state.run(cx, |config| {
                            config
                                .acquire_schemes_interactively()
                                .map(Update::SchemesAcquired)
                        });
                    },
                    cx,
                )),
        );
        let Some(schemes) = &self.schemes else {
            return list
                .child(empty(tr("schemes-not-loaded"), p))
                .into_any_element();
        };
        list = list.child(
            card(p)
                .child(div().flex_1().child(tr("scheme-hotkeys")))
                .child(
                    div()
                        .text_sm()
                        .text_color(p.muted)
                        .whitespace_normal()
                        .child(
                            schemes
                                .hotkeys
                                .clone()
                                .unwrap_or_else(|| tr("scheme-no-hotkeys")),
                        ),
                ),
        );
        let mut all: Vec<(&str, String)> = self
            .draft
            .iter()
            .map(|id| {
                let name = schemes
                    .available
                    .iter()
                    .find(|entry| entry.schema.id == *id)
                    .map_or_else(|| tr("scheme-missing"), |entry| entry.schema.name.clone());
                (id.as_str(), name)
            })
            .collect();
        all.extend(
            schemes
                .available
                .iter()
                .filter(|entry| !self.draft.contains(&entry.schema.id))
                .map(|entry| (entry.schema.id.as_str(), entry.schema.name.clone())),
        );
        if all.is_empty() {
            list = list.child(empty(tr("schemes-empty"), p));
        }
        for (i, (id, title)) in all.into_iter().enumerate() {
            let enabled = i < self.draft.len();
            let key = id.to_owned();
            let mut row = div()
                .flex()
                .items_center()
                .gap_3()
                .min_h(px(42.))
                .child(label(title, id.to_owned(), p))
                .child(button(
                    ("toggle", i),
                    tr(if enabled { "enabled" } else { "enable" }),
                    ButtonStyle {
                        enabled: !self.busy,
                        primary: enabled,
                    },
                    p,
                    move |state, cx| {
                        if let Some(index) = state.draft.iter().position(|id| id == &key) {
                            state.draft.remove(index);
                        } else {
                            state.draft.push(key.clone());
                        }
                        cx.notify();
                    },
                    cx,
                ));
            if enabled {
                let shift = |delta: isize| {
                    move |state: &mut Settings, cx: &mut Context<Self>| {
                        if let Some(other) = i.checked_add_signed(delta)
                            && i < state.draft.len()
                            && other < state.draft.len()
                        {
                            state.draft.swap(i, other);
                            cx.notify();
                        }
                    }
                };
                row = row
                    .child(button_content(
                        ("up", i),
                        tr("move-up").into(),
                        "↑",
                        ButtonStyle {
                            enabled: !self.busy && i > 0,
                            primary: false,
                        },
                        p,
                        shift(-1),
                        cx,
                    ))
                    .child(button_content(
                        ("down", i),
                        tr("move-down").into(),
                        "↓",
                        ButtonStyle {
                            enabled: !self.busy && i + 1 < self.draft.len(),
                            primary: false,
                        },
                        p,
                        shift(1),
                        cx,
                    ));
            }
            if let Some(details) = schemes.available.iter().find(|entry| entry.schema.id == id) {
                let expanded = self.expanded_scheme.as_deref() == Some(id);
                let key = id.to_owned();
                row = row.child(button_content(
                    ("scheme-details", i),
                    tr(if expanded {
                        "scheme-hide-details"
                    } else {
                        "scheme-show-details"
                    })
                    .into(),
                    if expanded { "⌃" } else { "⌄" },
                    ButtonStyle {
                        enabled: !self.busy,
                        primary: false,
                    },
                    p,
                    move |state, cx| {
                        state.expanded_scheme =
                            if state.expanded_scheme.as_deref() == Some(key.as_str()) {
                                None
                            } else {
                                Some(key.clone())
                            };
                        cx.notify();
                    },
                    cx,
                ));
                let mut scheme_card = card(p).flex_col().items_stretch().gap_2().child(row);
                if expanded {
                    scheme_card = scheme_card.child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .border_t_1()
                            .border_color(p.outline)
                            .pt_3()
                            .pb_1()
                            .gap_2()
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(p.muted)
                                    .child(tr("scheme-author")),
                            )
                            .child(
                                div().w_full().whitespace_normal().child(
                                    details
                                        .author
                                        .clone()
                                        .unwrap_or_else(|| tr("scheme-no-metadata")),
                                ),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(p.muted)
                                    .child(tr("scheme-description")),
                            )
                            .child(
                                div().w_full().whitespace_normal().child(
                                    details
                                        .description
                                        .clone()
                                        .unwrap_or_else(|| tr("scheme-no-metadata")),
                                ),
                            ),
                    );
                }
                list = list.child(scheme_card);
            } else {
                list = list.child(card(p).child(row.w_full()));
            }
        }
        list.into_any_element()
    }
}
