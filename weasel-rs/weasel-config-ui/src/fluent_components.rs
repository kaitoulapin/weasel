//! Reusable Fluent-style GPUI controls shared by both settings windows.

pub(crate) mod dropdown;
pub(crate) mod scrollbar;
pub(crate) mod toggle;

use crate::appearance::Palette;
use gpui::{Context, ElementId, SharedString, Window, div, prelude::*, px};

#[derive(Clone, Copy)]
pub(crate) struct ButtonStyle {
    pub(crate) enabled: bool,
    pub(crate) primary: bool,
}

pub(crate) fn themed_button<V: 'static>(
    id: impl Into<ElementId>,
    accessible_label: SharedString,
    content: impl IntoElement,
    style: ButtonStyle,
    palette: &Palette,
    action: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
    cx: &Context<V>,
) -> impl IntoElement {
    let (fg, fill, outline) = if !style.enabled {
        (
            palette.disabled_text,
            palette.disabled_fill,
            palette.disabled_outline,
        )
    } else if style.primary {
        (palette.on_accent, palette.accent, palette.accent)
    } else {
        (palette.fg, palette.surface, palette.outline)
    };
    let id: ElementId = id.into();
    div()
        .id(id.clone())
        .accessibility_id(id.to_string())
        .role(gpui::Role::Button)
        .aria_label(accessible_label)
        .flex_none()
        .px_3()
        .py_1()
        .rounded_md()
        .border_1()
        .border_color(outline)
        .bg(fill)
        .text_color(fg)
        .when(style.enabled, |el| {
            el.focusable()
                .tab_stop(true)
                .focus_visible(|s| {
                    s.border_color(if style.primary {
                        palette.on_accent
                    } else {
                        palette.accent
                    })
                })
                .cursor_pointer()
                .when(!style.primary, |el| el.hover(|s| s.bg(palette.hover)))
                .on_click(cx.listener(move |state, _, window, cx| action(state, window, cx)))
        })
        .child(content)
}

pub(crate) fn fluent_icon(glyph: &'static str) -> gpui::Div {
    // These glyphs are shared by the Windows 10 MDL2 and Fluent icon fonts.
    div()
        .w(px(20.))
        .flex_none()
        .font_family("Segoe MDL2 Assets")
        .text_size(px(16.))
        .child(glyph)
}

/// Fluent navigation selection mark. The parent must be relatively positioned.
/// Center the fixed-size mark even when the row grows to fit multiple lines.
pub(crate) fn selection_indicator(color: gpui::Rgba) -> gpui::Div {
    div()
        .absolute()
        .left_0()
        .top_0()
        .bottom_0()
        .w(px(3.))
        .flex()
        .items_center()
        .child(div().w(px(3.)).h(px(16.)).rounded_full().bg(color))
}

pub(crate) fn card(palette: &Palette) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap_3()
        .min_h(px(58.))
        .px_4()
        .py_2()
        .rounded_md()
        .border_1()
        .border_color(palette.outline)
        .bg(palette.card_fill)
}

pub(crate) fn label(
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    palette: &Palette,
) -> gpui::Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(div().truncate().child(title.into()))
        .child(
            div()
                .text_sm()
                .text_color(palette.muted)
                .truncate()
                .child(detail.into()),
        )
}

pub(crate) fn empty(text: impl Into<SharedString>, palette: &Palette) -> impl IntoElement {
    card(palette).text_color(palette.muted).child(text.into())
}
