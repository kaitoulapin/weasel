//! Rabbit-only experimental feature controls.
use super::{ButtonStyle, Settings, Update, button, card};
use crate::{appearance::Palette, localization::tr};
use gpui::{Context, div, prelude::*};
use weasel_config::{RenderBackend, VelloGpuBackend};

impl Settings {
    fn choose_render_backend(&mut self, backend: RenderBackend, cx: &mut Context<Self>) {
        if self.busy
            || !self
                .render_preferences
                .is_some_and(|settings| settings.rabbit_available)
            || self
                .render_preferences
                .is_some_and(|settings| settings.renderer == backend)
            || (backend == RenderBackend::Vello && !cfg!(feature = "vello"))
        {
            return;
        }
        self.run(cx, move |config| {
            config.set_render_backend(backend)?;
            config.render_preferences().map(Update::ExperimentalSaved)
        });
    }

    fn choose_vello_gpu_backend(&mut self, gpu: VelloGpuBackend, cx: &mut Context<Self>) {
        if self.busy
            || !cfg!(feature = "vello")
            || !self.render_preferences.is_some_and(|settings| {
                settings.rabbit_available
                    && settings.renderer == RenderBackend::Vello
                    && settings.gpu != gpu
            })
        {
            return;
        }
        self.run(cx, move |config| {
            config.set_vello_gpu_backend(gpu)?;
            config.render_preferences().map(Update::ExperimentalSaved)
        });
    }

    pub(super) fn experimental_page(&self, p: &Palette, cx: &Context<Self>) -> gpui::Div {
        let available = cfg!(feature = "vello");
        let current = self.render_preferences.map(|settings| settings.renderer);
        let gpu = self.render_preferences.map(|settings| settings.gpu);
        let rabbit_available = self
            .render_preferences
            .is_some_and(|settings| settings.rabbit_available);
        let gpu_enabled =
            available && rabbit_available && current == Some(RenderBackend::Vello) && !self.busy;
        let gpu_choice = |backend, id, label| {
            button(
                id,
                if gpu == Some(backend) {
                    format!("✓ {}", tr(label))
                } else {
                    tr(label)
                },
                ButtonStyle {
                    enabled: gpu_enabled,
                    primary: current == Some(RenderBackend::Vello) && gpu == Some(backend),
                },
                p,
                move |state, cx| state.choose_vello_gpu_backend(backend, cx),
                cx,
            )
        };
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
                        && rabbit_available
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
                            .when(
                                self.render_preferences.is_some() && !rabbit_available,
                                |el| {
                                    el.child(
                                        div()
                                            .text_sm()
                                            .text_color(p.muted)
                                            .child(tr("rabbit-unavailable")),
                                    )
                                },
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
                card(p)
                    .flex_col()
                    .items_start()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(tr("experimental-gpu-backend"))
                            .child("🐰"),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(p.muted)
                            .whitespace_normal()
                            .child(tr("experimental-gpu-description")),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(gpu_choice(
                                VelloGpuBackend::Auto,
                                "gpu-auto",
                                "experimental-gpu-auto",
                            ))
                            .child(gpu_choice(
                                VelloGpuBackend::Dx12,
                                "gpu-dx12",
                                "experimental-gpu-dx12",
                            ))
                            .child(gpu_choice(
                                VelloGpuBackend::Vulkan,
                                "gpu-vulkan",
                                "experimental-gpu-vulkan",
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
