use super::{Page, Settings, Update, controls::button, themes::slot_glyph};
use crate::{
    appearance::Palette,
    fluent_components::{ButtonStyle, card, fluent_icon, label},
    localization::tr,
};
use gpui::{AnyElement, Context, div, prelude::*};
use weasel_config::ThemeSlot;

impl Settings {
    pub(super) fn page_controls(&self, p: &Palette, cx: &Context<Self>) -> Option<AnyElement> {
        match self.page {
            Page::Schemes => {
                let schemes = self.schemes.as_ref()?;
                Some(
                    card(p)
                        .child(label(
                            localized!("schemes-count", "count" => self.draft.len()),
                            tr("schemes-apply-hint"),
                            p,
                        ))
                        .child(button(
                            "apply-schemes",
                            tr("apply-schemes"),
                            ButtonStyle {
                                enabled: !self.busy
                                    && !self.draft.is_empty()
                                    && self.draft != schemes.enabled,
                                primary: true,
                            },
                            p,
                            |state, cx| {
                                let ids = state.draft.clone();
                                state.run(cx, move |config| {
                                    config.set_schemes(&ids)?;
                                    Ok(Update::SchemesApplied(ids))
                                });
                            },
                            cx,
                        ))
                        .into_any_element(),
                )
            }
            Page::Themes => {
                let themes = self.themes.as_ref()?;
                let mut rows = div().flex().flex_col().gap_2();
                for slot in [ThemeSlot::Light, ThemeSlot::Dark] {
                    let name = |id| {
                        themes
                            .available
                            .iter()
                            .find(|(key, _)| key == id)
                            .map_or(id, |(_, name)| name.as_str())
                    };
                    let current = match self.current_theme(slot) {
                        Some(id) => name(id).to_owned(),
                        None if slot == ThemeSlot::Dark => tr("theme-follow-light"),
                        None => tr("theme-not-set"),
                    };
                    let description = self.theme_draft.get(slot).map_or_else(
                        || current.clone(),
                        |pending| localized!("theme-pending", "current" => current.as_str(), "pending" => name(pending)),
                    );
                    rows = rows.child(
                        card(p)
                            .child(fluent_icon(slot_glyph(slot)))
                            .child(label(
                                tr(match slot {
                                    ThemeSlot::Light => "current-light-theme",
                                    ThemeSlot::Dark => "current-dark-theme",
                                }),
                                description,
                                p,
                            ))
                            .child(self.theme_edit_button(
                                match slot {
                                    ThemeSlot::Light => "edit-current-light-theme",
                                    ThemeSlot::Dark => "edit-current-dark-theme",
                                },
                                self.theme_draft.edit_target(themes, slot),
                                p,
                                cx,
                            )),
                    );
                }
                Some(rows.into_any_element())
            }
            _ => None,
        }
    }
}
