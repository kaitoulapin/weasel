//! Rabbit-only experimental feature controls.
use super::{ButtonStyle, Settings, Update, button, card};
use crate::{appearance::Palette, localization::tr};
use gpui::{Context, div, prelude::*};
use weasel_config::RenderBackend;

impl Settings {
    fn choose_render_backend(&mut self, backend: RenderBackend, cx: &mut Context<Self>) {
        if self.busy
            || self.render_backend.is_none()
            || self.render_backend == Some(backend)
            || (backend == RenderBackend::Vello && !cfg!(feature = "vello"))
        {
            return;
        }
        self.run(cx, move |config| {
            config.set_render_backend(backend)?;
            config.render_backend().map(Update::ExperimentalSaved)
        });
    }

    pub(super) fn experimental_page(&self, p: &Palette, cx: &Context<Self>) -> gpui::Div {
        let available = cfg!(feature = "vello");
        let current = self.render_backend;
        let choice = |backend, id, label| {
            button(
                id,
                if current == Some(backend) {
                    format!("✓ {}", tr(label))
                } else {
                    tr(label)
                },
                ButtonStyle {
                    enabled: !self.busy
                        && current.is_some()
                        && (backend == RenderBackend::D2d || available),
                    primary: current == Some(backend),
                },
                p,
                move |state, cx| state.choose_render_backend(backend, cx),
                cx,
            )
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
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
                                    .child(tr("experimental-render-backend"))
                                    .child("🐰"),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(p.muted)
                                    .whitespace_normal()
                                    .child(tr("experimental-render-description")),
                            )
                            .when(!available, |el| {
                                el.child(
                                    div()
                                        .text_sm()
                                        .text_color(p.muted)
                                        .child(tr("experimental-vello-unavailable")),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(choice(
                                RenderBackend::D2d,
                                "backend-d2d",
                                "experimental-d2d",
                            ))
                            .child(choice(
                                RenderBackend::Vello,
                                "backend-vello",
                                "experimental-vello",
                            )),
                    ),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(p.muted)
                    .child(format!("🐰 {}", tr("rabbit-extension"))),
            )
    }
}
