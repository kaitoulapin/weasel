//! Settings-specific button adapters enforce the busy-state policy.
use super::Settings;
use crate::{
    appearance::Palette,
    fluent_components::{ButtonStyle, themed_button},
};
use gpui::{Context, ElementId, SharedString, Window, prelude::*};

pub(super) fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    style: ButtonStyle,
    palette: &Palette,
    action: impl Fn(&mut Settings, &mut Context<Settings>) + 'static,
    cx: &Context<Settings>,
) -> impl IntoElement {
    let label = label.into();
    button_content(id, label.clone(), label, style, palette, action, cx)
}

pub(super) fn button_content(
    id: impl Into<ElementId>,
    accessible_label: SharedString,
    content: impl IntoElement,
    style: ButtonStyle,
    palette: &Palette,
    action: impl Fn(&mut Settings, &mut Context<Settings>) + 'static,
    cx: &Context<Settings>,
) -> impl IntoElement {
    window_button_content(
        id,
        accessible_label,
        content,
        style,
        palette,
        move |state, _, cx| action(state, cx),
        cx,
    )
}

pub(super) fn file_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    style: ButtonStyle,
    palette: &Palette,
    action: impl Fn(&mut Settings, &Window, &mut Context<Settings>) + 'static,
    cx: &Context<Settings>,
) -> impl IntoElement {
    let label = label.into();
    window_button_content(id, label.clone(), label, style, palette, action, cx)
}

pub(super) fn window_button_content(
    id: impl Into<ElementId>,
    accessible_label: SharedString,
    content: impl IntoElement,
    style: ButtonStyle,
    palette: &Palette,
    action: impl Fn(&mut Settings, &Window, &mut Context<Settings>) + 'static,
    cx: &Context<Settings>,
) -> impl IntoElement {
    themed_button(
        id,
        accessible_label,
        content,
        style,
        palette,
        move |state, window, cx| {
            if !state.busy {
                action(state, window, cx);
            }
        },
        cx,
    )
}
