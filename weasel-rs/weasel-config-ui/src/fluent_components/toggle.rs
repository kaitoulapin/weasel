//! Shared Fluent-style switch with an optional inherited (mixed) state.

use crate::{appearance::Palette, motion};
use gpui::{AnimationExt, Context, KeyDownEvent, div, prelude::*, px};

pub(crate) struct ToggleVisual {
    pub label: String,
    pub status: String,
    pub checked: Option<bool>,
    pub enabled: bool,
}

pub(crate) fn fluent_toggle<V: 'static>(
    id: &'static str,
    visual: ToggleVisual,
    p: &Palette,
    toggle: fn(&mut V, &mut Context<V>),
    cx: &Context<V>,
) -> gpui::Div {
    let on = visual.checked == Some(true);
    let (track, border, thumb) = if !visual.enabled {
        (p.disabled_fill, p.disabled_outline, p.disabled_text)
    } else if on {
        (p.accent, p.accent, p.on_accent)
    } else {
        (p.surface, p.muted, p.muted)
    };
    div()
        .flex()
        .items_center()
        .flex_none()
        .gap_3()
        .child(
            div()
                .text_sm()
                .text_color(if visual.enabled {
                    p.fg
                } else {
                    p.disabled_text
                })
                .child(visual.status.clone()),
        )
        .child(
            div()
                .id(id)
                .accessibility_id(id)
                .role(gpui::Role::Switch)
                .aria_label(format!("{} ({})", visual.label, visual.status))
                .aria_toggled(match visual.checked {
                    Some(true) => gpui::Toggled::True,
                    Some(false) => gpui::Toggled::False,
                    None => gpui::Toggled::Mixed,
                })
                .w(px(40.))
                .h(px(20.))
                .flex_none()
                .flex()
                .items_center()
                .px(px(3.))
                .rounded_full()
                .border_1()
                .border_color(border)
                .bg(track)
                .when(visual.enabled, |el| {
                    el.focusable()
                        .tab_stop(true)
                        .focus_visible(|style| style.border_color(p.fg))
                        .cursor_pointer()
                        .when(!on, |el| el.hover(|style| style.bg(p.hover)))
                        .on_click(cx.listener(move |state, _, _, cx| toggle(state, cx)))
                        .on_key_down(cx.listener(move |state, event: &KeyDownEvent, _, cx| {
                            if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                                if !event.is_held {
                                    toggle(state, cx);
                                }
                                cx.stop_propagation();
                            }
                        }))
                })
                .child(
                    div()
                        .relative()
                        .size(px(12.))
                        .rounded_full()
                        .bg(thumb)
                        .with_spring(
                            ("switch-thumb", 0_u64),
                            motion::switch_spring(motion::thumb_offset(visual.checked)),
                            |thumb, offset| thumb.left(offset),
                        ),
                ),
        )
}
