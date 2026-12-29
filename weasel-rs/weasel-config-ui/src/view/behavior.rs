//! Input behavior controls, independent of scheme installation and appearance.
use super::{Settings, Update};
use crate::{
    appearance::Palette,
    fluent_components::{
        card,
        toggle::{ToggleVisual, fluent_toggle},
    },
    localization::tr,
};
use gpui::{Context, div, prelude::*};
use weasel_config::BehaviorOption;

impl Settings {
    fn change_behavior(&mut self, option: BehaviorOption, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(current) = self.behavior else {
            return;
        };
        if !current.supports(option) {
            return;
        }
        let enabled = match option {
            BehaviorOption::GlobalAscii => !current.global_ascii,
            BehaviorOption::GlobalSchema => !current.global_schema,
            BehaviorOption::DiscardExternalPreedit => {
                !current.discard_preedit_on_external_termination
            }
        };
        self.run(cx, move |config| {
            config.set_input_behavior(option, enabled)?;
            config.input_behavior().map(Update::BehaviorSaved)
        });
    }

    fn toggle_global_ascii(&mut self, cx: &mut Context<Self>) {
        self.change_behavior(BehaviorOption::GlobalAscii, cx);
    }
    fn toggle_global_schema(&mut self, cx: &mut Context<Self>) {
        self.change_behavior(BehaviorOption::GlobalSchema, cx);
    }

    fn toggle_discard_external_preedit(&mut self, cx: &mut Context<Self>) {
        self.change_behavior(BehaviorOption::DiscardExternalPreedit, cx);
    }

    pub(super) fn behavior_page(&self, p: &Palette, cx: &Context<Self>) -> gpui::Div {
        let mut rows = div().flex().flex_col().gap_2();
        let values = self.behavior;
        for (id, title, description, checked, rabbit, action) in [
            (
                "behavior-global-ascii",
                "behavior-global-ascii",
                "behavior-global-ascii-description",
                values.map(|v| v.global_ascii),
                false,
                Self::toggle_global_ascii as fn(&mut Self, &mut Context<Self>),
            ),
            (
                "behavior-global-schema",
                "behavior-global-schema",
                "behavior-global-schema-description",
                values.map(|v| v.global_schema),
                true,
                Self::toggle_global_schema,
            ),
            (
                "behavior-discard-external-preedit",
                "behavior-discard-external-preedit",
                "behavior-discard-external-preedit-description",
                values.map(|v| v.discard_preedit_on_external_termination),
                true,
                Self::toggle_discard_external_preedit,
            ),
        ] {
            let label = tr(title);
            let unavailable = rabbit && values.is_some_and(|v| !v.rabbit_available);
            rows = rows.child(
                card(p)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(label.clone())
                                    .when(rabbit, |el| el.child(div().flex_none().child("🐰"))),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(p.muted)
                                    .whitespace_normal()
                                    .child(tr(description)),
                            )
                            .when(unavailable, |el| {
                                el.child(
                                    div()
                                        .text_sm()
                                        .text_color(p.muted)
                                        .child(tr("rabbit-unavailable")),
                                )
                            }),
                    )
                    .child(fluent_toggle(
                        id,
                        ToggleVisual {
                            label: if rabbit {
                                format!("{label}: {}", tr("rabbit-extension"))
                            } else {
                                label
                            },
                            status: tr(match checked {
                                Some(true) => "style-choice-true",
                                Some(false) => "style-choice-false",
                                None => "behavior-not-loaded",
                            }),
                            checked,
                            enabled: !self.busy && checked.is_some() && !unavailable,
                        },
                        p,
                        action,
                        cx,
                    )),
            );
        }
        rows.child(
            div()
                .text_sm()
                .text_color(p.muted)
                .child(format!("🐰 {}", tr("rabbit-extension"))),
        )
    }
}
