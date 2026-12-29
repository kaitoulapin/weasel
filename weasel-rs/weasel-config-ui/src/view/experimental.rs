//! Rabbit-only experimental feature controls.
use super::{Page, Settings, Update};
use crate::{
    appearance::Palette,
    fluent_components::{
        card,
        dropdown::{Choice, Dropdown, KeyAction, PopupOptions, TriggerOptions},
        toggle::{ToggleVisual, fluent_toggle},
    },
    localization::tr,
};
use gpui::{AnyElement, Context, Task, div, prelude::*, px};
use weasel_config::{
    Config, D2dDevicePreference, DrawingDevice, RenderBackend, RenderPreferences, RenderStatusKind,
    RendererPriority, VelloGpuBackend,
};

const RENDERERS: [(RenderBackend, &str); 2] = [
    (RenderBackend::D2d, "experimental-d2d"),
    (RenderBackend::Vello, "experimental-vello"),
];
const GPU_APIS: [(VelloGpuBackend, &str); 3] = [
    (VelloGpuBackend::Auto, "experimental-gpu-auto"),
    (VelloGpuBackend::Dx12, "experimental-gpu-dx12"),
    (VelloGpuBackend::Vulkan, "experimental-gpu-vulkan"),
];

const D2D_DEVICES: [(D2dDevicePreference, &str); 2] = [
    (D2dDevicePreference::GpuFirst, "experimental-d2d-gpu-first"),
    (D2dDevicePreference::CpuFirst, "experimental-d2d-cpu-first"),
];
const PRIORITIES: [(RendererPriority, &str); 3] = [
    (RendererPriority::Normal, "experimental-priority-normal"),
    (
        RendererPriority::AboveNormal,
        "experimental-priority-above-normal",
    ),
    (RendererPriority::High, "experimental-priority-high"),
];
fn priority_visible(p: Option<RenderPreferences>) -> bool {
    cfg!(feature = "independent-rendering-settings")
        && p.is_some_and(|p| p.rabbit_available && p.independent_rendering)
}
fn d2d_selected(p: Option<RenderPreferences>) -> bool {
    p.is_some_and(|p| p.renderer == RenderBackend::D2d)
}
fn device_selected(p: Option<RenderPreferences>) -> Option<usize> {
    if d2d_selected(p) {
        selected(&D2D_DEVICES, p.map(|p| p.d2d_device))
    } else {
        selected(&GPU_APIS, p.map(|p| p.gpu))
    }
}
#[derive(Default)]
pub(super) struct ExperimentalDropdowns {
    renderer: Dropdown,
    gpu: Dropdown,
    priority: Dropdown,
}

fn selected<T: PartialEq>(items: &[(T, &str)], value: Option<T>) -> Option<usize> {
    let value = value?;
    items.iter().position(|(item, _)| *item == value)
}

fn label<T>(items: &[(T, &str)], index: Option<usize>) -> String {
    index.map_or_else(|| tr("behavior-not-loaded"), |i| tr(items[i].1))
}

fn choices<T>(items: &[(T, &str)]) -> Vec<Choice> {
    items
        .iter()
        .map(|(_, key)| Choice {
            label: tr(key),
            detail: None,
        })
        .collect()
}

fn enabled(preferences: Option<RenderPreferences>, busy: bool) -> (bool, bool) {
    let renderer = !busy
        && preferences.is_some_and(|p| {
            p.rabbit_available
                && (!cfg!(feature = "independent-rendering-settings") || p.independent_rendering)
        });
    let gpu = renderer
        && preferences.is_some_and(|p| {
            p.renderer == RenderBackend::Vello || cfg!(feature = "independent-rendering-settings")
        });
    (renderer, gpu)
}

impl Settings {
    /// Read the diagnostic journal independently of the deployer mutex.
    /// Poll only while the experimental page is selected.
    pub(super) fn watch_experimental_status(&mut self, cx: &mut Context<Self>) {
        self.render_status_task = Task::ready(());
        self.render_status = None;
        if self.page != Page::Experimental {
            return;
        }
        self.render_status_task = cx.spawn(async move |this, cx| {
            loop {
                let status = cx
                    .background_executor()
                    .spawn(async { Config.render_status().ok().flatten() })
                    .await;
                if this
                    .update(cx, |state, cx| {
                        if state.render_status != status {
                            state.render_status = status;
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(1))
                    .await;
            }
        });
    }

    fn render_status_card(&self, p: &Palette) -> gpui::Div {
        let value = tr(match self.render_status.as_ref().map(|s| s.kind) {
            None => "experimental-status-unavailable",
            Some(RenderStatusKind::Pending) => "experimental-status-pending",
            Some(RenderStatusKind::Direct2d) => "experimental-d2d",
            Some(RenderStatusKind::Direct2dFallback) => "experimental-status-d2d-fallback",
            Some(RenderStatusKind::Direct2dIndependentComposition) => {
                "experimental-status-d2d-composition"
            }
            Some(RenderStatusKind::Direct2dIndependent) => "experimental-status-d2d-independent",
            Some(RenderStatusKind::VelloDx12Composition) => "experimental-status-dx12-composition",
            Some(RenderStatusKind::VelloDx12Readback) => "experimental-status-dx12-readback",
            Some(RenderStatusKind::VelloVulkanReadback) => "experimental-status-vulkan",
            Some(RenderStatusKind::VelloVulkanComposition) => {
                "experimental-status-vulkan-composition"
            }
            Some(RenderStatusKind::Failed) => "experimental-status-failed",
        });
        card(p)
            .flex_col()
            .items_start()
            .child(tr("experimental-status"))
            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(value))
            .child(
                div()
                    .text_sm()
                    .text_color(p.muted)
                    .whitespace_normal()
                    .child(tr("experimental-status-description")),
            )
            .when_some(
                self.render_status.as_ref().and_then(|s| s.drawing_device),
                |el, device| {
                    let value = tr(match device {
                        DrawingDevice::Warp => "experimental-drawing-device-warp",
                        DrawingDevice::Hardware => "experimental-drawing-device-hardware",
                        DrawingDevice::Software => "experimental-drawing-device-software",
                    });
                    el.child(div().text_sm().text_color(p.muted).child(format!(
                        "{}: {value}",
                        tr("experimental-drawing-device-actual")
                    )))
                },
            )
            .when_some(
                self.render_status
                    .as_ref()
                    .and_then(|s| s.process_priority.as_deref())
                    .filter(|_| priority_visible(self.render_preferences)),
                |el, priority| {
                    let value = match priority {
                        "normal" => tr("experimental-priority-normal"),
                        "above_normal" => tr("experimental-priority-above-normal-actual"),
                        "high" => tr("experimental-priority-high"),
                        _ => priority.to_owned(),
                    };
                    el.child(
                        div()
                            .text_sm()
                            .text_color(p.muted)
                            .child(format!("{}: {value}", tr("experimental-priority-actual"))),
                    )
                },
            )
            .when_some(
                self.render_status.as_ref().filter(|s| !s.detail.is_empty()),
                |el, status| {
                    el.child(
                        div()
                            .text_sm()
                            .text_color(p.muted)
                            .whitespace_normal()
                            .child(status.detail.clone()),
                    )
                },
            )
    }
    fn toggle_independent_rendering(&mut self, cx: &mut Context<Self>) {
        let Some(preferences) = self.render_preferences else {
            return;
        };
        if self.busy || !preferences.rabbit_available {
            return;
        }
        self.close_experimental_popup(cx);
        self.run(cx, move |config| {
            config.set_independent_rendering(!preferences.independent_rendering)?;
            config.render_preferences().map(Update::ExperimentalSaved)
        });
    }

    fn toggle_renderer_owned_presentation(&mut self, cx: &mut Context<Self>) {
        let Some(preferences) = self.render_preferences else {
            return;
        };
        if self.busy || !preferences.rabbit_available || !preferences.independent_rendering {
            return;
        }
        self.close_experimental_popup(cx);
        self.run(cx, move |config| {
            config.set_renderer_owned_presentation(!preferences.renderer_owned_presentation)?;
            config.render_preferences().map(Update::ExperimentalSaved)
        });
    }

    fn toggle_disable_render_fallback(&mut self, cx: &mut Context<Self>) {
        let Some(preferences) = self.render_preferences else {
            return;
        };
        if self.busy || !preferences.rabbit_available || !preferences.independent_rendering {
            return;
        }
        self.close_experimental_popup(cx);
        self.run(cx, move |config| {
            config.set_disable_render_fallback(!preferences.disable_render_fallback)?;
            config.render_preferences().map(Update::ExperimentalSaved)
        });
    }

    fn toggle_render_popup(&mut self, cx: &mut Context<Self>) {
        if !enabled(self.render_preferences, self.busy).0 {
            return;
        }
        self.experimental_dropdowns.gpu.close();
        self.experimental_dropdowns.priority.close();
        self.experimental_dropdowns.renderer.toggle(selected(
            &RENDERERS,
            self.render_preferences.map(|p| p.renderer),
        ));
        cx.notify();
    }

    fn toggle_gpu_popup(&mut self, cx: &mut Context<Self>) {
        if !enabled(self.render_preferences, self.busy).1 {
            return;
        }
        self.experimental_dropdowns.renderer.close();
        self.experimental_dropdowns.priority.close();
        self.experimental_dropdowns
            .gpu
            .toggle(device_selected(self.render_preferences));
        cx.notify();
    }

    fn toggle_priority_popup(&mut self, cx: &mut Context<Self>) {
        if self.busy || !priority_visible(self.render_preferences) {
            return;
        }
        self.experimental_dropdowns.renderer.close();
        self.experimental_dropdowns.gpu.close();
        self.experimental_dropdowns.priority.toggle(selected(
            &PRIORITIES,
            self.render_preferences.map(|p| p.renderer_priority),
        ));
        cx.notify();
    }

    fn choose_priority(&mut self, index: usize, cx: &mut Context<Self>) {
        self.close_experimental_popup(cx);
        let Some(&(priority, _)) = PRIORITIES.get(index) else {
            return;
        };
        if self.busy
            || !priority_visible(self.render_preferences)
            || self
                .render_preferences
                .is_some_and(|p| p.renderer_priority == priority)
        {
            return;
        }
        self.run(cx, move |config| {
            config.set_renderer_priority(priority)?;
            config.render_preferences().map(Update::ExperimentalSaved)
        });
    }

    pub(super) fn close_experimental_popup(&mut self, cx: &mut Context<Self>) {
        let renderer = self.experimental_dropdowns.renderer.close();
        let gpu = self.experimental_dropdowns.gpu.close();
        let priority = self.experimental_dropdowns.priority.close();
        if renderer || gpu || priority {
            cx.notify();
        }
    }

    fn choose_renderer(&mut self, index: usize, cx: &mut Context<Self>) {
        self.close_experimental_popup(cx);
        let Some(&(backend, _)) = RENDERERS.get(index) else {
            return;
        };
        if !enabled(self.render_preferences, self.busy).0
            || self
                .render_preferences
                .is_some_and(|p| p.renderer == backend)
        {
            return;
        }
        self.run(cx, move |config| {
            config.set_render_backend(backend)?;
            config.render_preferences().map(Update::ExperimentalSaved)
        });
    }

    fn choose_gpu(&mut self, index: usize, cx: &mut Context<Self>) {
        self.close_experimental_popup(cx);
        if !enabled(self.render_preferences, self.busy).1 {
            return;
        }
        if d2d_selected(self.render_preferences) {
            let Some(&(device, _)) = D2D_DEVICES.get(index) else {
                return;
            };
            if self
                .render_preferences
                .is_some_and(|p| p.d2d_device == device)
            {
                return;
            }
            self.run(cx, move |config| {
                config.set_d2d_device_preference(device)?;
                config.render_preferences().map(Update::ExperimentalSaved)
            });
            return;
        }
        let Some(&(gpu, _)) = GPU_APIS.get(index) else {
            return;
        };
        if !enabled(self.render_preferences, self.busy).1
            || self.render_preferences.is_some_and(|p| p.gpu == gpu)
        {
            return;
        }
        self.run(cx, move |config| {
            config.set_vello_gpu_backend(gpu)?;
            config.render_preferences().map(Update::ExperimentalSaved)
        });
    }

    pub(super) fn experimental_popup_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let renderer = self.experimental_dropdowns.renderer.is_open();
        let priority = self.experimental_dropdowns.priority.is_open();
        let action = if priority {
            self.experimental_dropdowns
                .priority
                .key(key, PRIORITIES.len())
        } else if renderer {
            self.experimental_dropdowns
                .renderer
                .key(key, RENDERERS.len())
        } else {
            self.experimental_dropdowns.gpu.key(
                key,
                if d2d_selected(self.render_preferences) {
                    D2D_DEVICES.len()
                } else {
                    GPU_APIS.len()
                },
            )
        };
        match action {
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
                if priority {
                    self.choose_priority(index, cx);
                } else if renderer {
                    self.choose_renderer(index, cx);
                } else {
                    self.choose_gpu(index, cx);
                }
                true
            }
        }
    }

    pub(super) fn experimental_popup(&self, p: &Palette, cx: &Context<Self>) -> Option<AnyElement> {
        if self.page != Page::Experimental {
            return None;
        }
        let preference = self.render_preferences?;
        let (renderer_enabled, gpu_enabled) = enabled(Some(preference), self.busy);
        if !self.busy
            && priority_visible(Some(preference))
            && self.experimental_dropdowns.priority.is_open()
        {
            self.experimental_dropdowns.priority.popup(
                PopupOptions {
                    id: "experimental-priority-popup",
                    choices: choices(&PRIORITIES),
                    selected: selected(&PRIORITIES, Some(preference.renderer_priority)),
                },
                p,
                Self::choose_priority,
                Self::close_experimental_popup,
                cx,
            )
        } else if renderer_enabled && self.experimental_dropdowns.renderer.is_open() {
            self.experimental_dropdowns.renderer.popup(
                PopupOptions {
                    id: "experimental-render-popup",
                    choices: choices(&RENDERERS),
                    selected: selected(&RENDERERS, Some(preference.renderer)),
                },
                p,
                Self::choose_renderer,
                Self::close_experimental_popup,
                cx,
            )
        } else if gpu_enabled && self.experimental_dropdowns.gpu.is_open() {
            self.experimental_dropdowns.gpu.popup(
                PopupOptions {
                    id: "experimental-gpu-popup",
                    choices: if preference.renderer == RenderBackend::D2d {
                        choices(&D2D_DEVICES)
                    } else {
                        choices(&GPU_APIS)
                    },
                    selected: device_selected(Some(preference)),
                },
                p,
                Self::choose_gpu,
                Self::close_experimental_popup,
                cx,
            )
        } else {
            None
        }
    }

    pub(super) fn experimental_page(&self, p: &Palette, cx: &Context<Self>) -> gpui::Div {
        let (renderer_enabled, gpu_enabled) = enabled(self.render_preferences, self.busy);
        let renderer = selected(&RENDERERS, self.render_preferences.map(|v| v.renderer));
        let gpu = device_selected(self.render_preferences);
        let d2d = d2d_selected(self.render_preferences);
        let (device_title, device_description, device_label) = if d2d {
            (
                "experimental-d2d-device",
                "experimental-d2d-device-description",
                label(&D2D_DEVICES, gpu),
            )
        } else {
            (
                "experimental-gpu-backend",
                "experimental-gpu-description",
                label(&GPU_APIS, gpu),
            )
        };
        let unavailable = self.render_preferences.is_some_and(|v| !v.rabbit_available);
        let side = |title, description, rabbit_unavailable| {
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
                        .child(tr(title))
                        .child(div().flex_none().child("🐰")),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(p.muted)
                        .whitespace_normal()
                        .child(tr(description)),
                )
                .when(rabbit_unavailable, |el| {
                    el.child(
                        div()
                            .text_sm()
                            .text_color(p.muted)
                            .child(tr("rabbit-unavailable")),
                    )
                })
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .when(cfg!(feature = "independent-rendering-settings"), |el| {
                let checked = self.render_preferences.map(|p| p.independent_rendering);
                el.child(
                    card(p)
                        .child(side(
                            "experimental-independent-rendering",
                            "experimental-independent-rendering-description",
                            unavailable,
                        ))
                        .child(fluent_toggle(
                            "experimental-independent-rendering",
                            ToggleVisual {
                                label: tr("experimental-independent-rendering"),
                                status: tr(match checked {
                                    Some(true) => "style-choice-true",
                                    Some(false) => "style-choice-false",
                                    None => "behavior-not-loaded",
                                }),
                                checked,
                                enabled: !self.busy && checked.is_some() && !unavailable,
                            },
                            p,
                            Self::toggle_independent_rendering,
                            cx,
                        )),
                )
            })
            .when(cfg!(feature = "independent-rendering-settings"), |el| {
                let checked = self
                    .render_preferences
                    .map(|p| p.renderer_owned_presentation);
                el.child(
                    card(p)
                        .child(side(
                            "experimental-renderer-owned",
                            "experimental-renderer-owned-description",
                            unavailable,
                        ))
                        .child(fluent_toggle(
                            "experimental-renderer-owned",
                            ToggleVisual {
                                label: tr("experimental-renderer-owned"),
                                status: tr(match checked {
                                    Some(true) => "style-choice-true",
                                    Some(false) => "style-choice-false",
                                    None => "behavior-not-loaded",
                                }),
                                checked,
                                enabled: renderer_enabled,
                            },
                            p,
                            Self::toggle_renderer_owned_presentation,
                            cx,
                        )),
                )
            })
            .when(
                cfg!(feature = "independent-rendering-settings")
                    && !self
                        .render_preferences
                        .is_some_and(|p| p.renderer_owned_presentation),
                |el| {
                    let checked = self.render_preferences.map(|p| p.disable_render_fallback);
                    el.child(
                        card(p)
                            .child(side(
                                "experimental-disable-fallback",
                                "experimental-disable-fallback-description",
                                unavailable,
                            ))
                            .child(fluent_toggle(
                                "experimental-disable-fallback",
                                ToggleVisual {
                                    label: tr("experimental-disable-fallback"),
                                    status: tr(match checked {
                                        Some(true) => "style-choice-true",
                                        Some(false) => "style-choice-false",
                                        None => "behavior-not-loaded",
                                    }),
                                    checked,
                                    enabled: renderer_enabled,
                                },
                                p,
                                Self::toggle_disable_render_fallback,
                                cx,
                            )),
                    )
                },
            )
            .child(
                card(p)
                    .child(side(
                        "experimental-render-backend",
                        "experimental-render-description",
                        unavailable,
                    ))
                    .child(self.experimental_dropdowns.renderer.trigger(
                        TriggerOptions {
                            id: "experimental-render-expand",
                            title: tr("experimental-render-backend"),
                            value: label(&RENDERERS, renderer),
                            width: px(184.),
                            enabled: renderer_enabled,
                        },
                        p,
                        Self::toggle_render_popup,
                        cx,
                    )),
            )
            .child(
                card(p)
                    .child(side(device_title, device_description, false))
                    .child(self.experimental_dropdowns.gpu.trigger(
                        TriggerOptions {
                            id: "experimental-gpu-expand",
                            title: tr(device_title),
                            value: device_label,
                            width: px(184.),
                            enabled: gpu_enabled,
                        },
                        p,
                        Self::toggle_gpu_popup,
                        cx,
                    )),
            )
            .when(priority_visible(self.render_preferences), |el| {
                el.child(
                    card(p)
                        .child(side(
                            "experimental-priority",
                            "experimental-priority-description",
                            false,
                        ))
                        .child(self.experimental_dropdowns.priority.trigger(
                            TriggerOptions {
                                id: "experimental-priority-expand",
                                title: tr("experimental-priority"),
                                value: label(
                                    &PRIORITIES,
                                    selected(
                                        &PRIORITIES,
                                        self.render_preferences.map(|p| p.renderer_priority),
                                    ),
                                ),
                                width: px(184.),
                                enabled: !self.busy,
                            },
                            p,
                            Self::toggle_priority_popup,
                            cx,
                        )),
                )
            })
            .child(self.render_status_card(p))
            .child(
                div()
                    .text_sm()
                    .text_color(p.muted)
                    .child(format!("🐰 {}", tr("rabbit-extension"))),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_choice_tracks_renderer_and_rabbit_configuration() {
        let mut preferences = RenderPreferences::default();
        assert_eq!(enabled(None, false), (false, false));
        assert!(!priority_visible(None));
        assert!(!priority_visible(Some(preferences)));
        assert_eq!(enabled(Some(preferences), false), (false, false));
        preferences.rabbit_available = true;
        if cfg!(feature = "independent-rendering-settings") {
            assert_eq!(enabled(Some(preferences), false), (false, false));
        }
        preferences.independent_rendering = true;
        assert_eq!(
            priority_visible(Some(preferences)),
            cfg!(feature = "independent-rendering-settings")
        );
        assert_eq!(
            selected(&PRIORITIES, Some(preferences.renderer_priority)),
            Some(1)
        );
        assert_eq!(
            enabled(Some(preferences), false),
            (true, cfg!(feature = "independent-rendering-settings"))
        );
        preferences.renderer = RenderBackend::Vello;
        preferences.gpu = VelloGpuBackend::Vulkan;
        assert_eq!(enabled(Some(preferences), false), (true, true));
        assert_eq!(enabled(Some(preferences), true), (false, false));
        assert_eq!(selected(&RENDERERS, Some(preferences.renderer)), Some(1));
        assert_eq!(selected(&GPU_APIS, Some(preferences.gpu)), Some(2));
        preferences.renderer = RenderBackend::D2d;
        assert_eq!(device_selected(Some(preferences)), Some(1));
        preferences.d2d_device = D2dDevicePreference::GpuFirst;
        assert_eq!(device_selected(Some(preferences)), Some(0));
        assert_eq!(
            enabled(Some(preferences), false),
            (true, cfg!(feature = "independent-rendering-settings"))
        );
        assert_eq!(selected(&GPU_APIS, Some(preferences.gpu)), Some(2));
    }
}
