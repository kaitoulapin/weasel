use gpui::{
    App, Bounds, ContentMask, Div, HitboxBehavior, MouseButton, MouseDownEvent, TextAlign, TextRun,
    canvas, div, fill, point, px, size,
};

use super::*;

/// A single-line Fluent field. Selection decorates text, never the field
/// surface, and the insertion caret is painted separately from the content.
pub(super) struct InputVisual<'a> {
    pub text: &'a str,
    pub caret: usize,
    pub selected: bool,
    pub focused: bool,
    pub caret_visible: bool,
}

fn boundary(text: &str, index: usize) -> usize {
    let mut index = index.min(text.len());
    while !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

pub(super) fn fluent_input(
    state: InputVisual<'_>,
    palette: &Palette,
    on_click: impl Fn(usize, bool, &mut Window, &mut App) + 'static,
) -> Div {
    // Preserve byte offsets even when a pre-existing value contains newlines.
    let text = state.text.replace(['\r', '\n'], " ");
    let caret = boundary(&text, state.caret);
    let focused = state.focused;
    let selected = focused && state.selected;
    let visible = focused && !selected && state.caret_visible;
    let text_color = if selected {
        palette.on_accent
    } else {
        palette.fg
    };
    let selection = palette.accent;
    let caret_color = palette.fg;
    let len = text.len();
    let line = canvas(
        move |bounds, window, _| {
            let hit = window.insert_hitbox(bounds, HitboxBehavior::BlockMouseExceptScroll);
            let style = window.text_style();
            let run = TextRun {
                len,
                font: style.font(),
                color: text_color.into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let shaped = if len == 0 {
                gpui::ShapedLine::default()
            } else {
                window.text_system().shape_line(
                    text.into(),
                    style.font_size.to_pixels(window.rem_size()),
                    &[run],
                    None,
                )
            };
            let cursor_x = shaped.x_for_index(caret);
            let offset = if focused {
                (cursor_x - (bounds.size.width - px(2.))).max(px(0.))
            } else {
                px(0.)
            };
            (hit, shaped, cursor_x, offset)
        },
        move |bounds, (hit, shaped, cursor_x, offset), window, cx| {
            let line_height = px(20.);
            let origin = point(
                bounds.left() - offset,
                bounds.top() + (bounds.size.height - line_height) * 0.5,
            );
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                if selected && len > 0 {
                    window.paint_quad(fill(
                        Bounds::new(origin, size(shaped.width(), line_height)),
                        selection,
                    ));
                }
                if len > 0 {
                    let _ = shaped.paint(origin, line_height, TextAlign::Left, None, window, cx);
                }
                if visible {
                    window.paint_quad(fill(
                        Bounds::new(
                            point(origin.x + cursor_x, origin.y + px(1.)),
                            size(px(1.5), line_height - px(2.)),
                        ),
                        caret_color,
                    ));
                }
            });
            let hit_id = hit.id;
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if phase.capture() && event.button == MouseButton::Left && hit_id.is_hovered(window)
                {
                    let index = boundary(
                        &shaped.text,
                        shaped.closest_index_for_x(event.position.x - origin.x),
                    );
                    on_click(index, event.click_count > 1, window, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                }
            });
        },
    )
    .w_full()
    .h(px(20.));

    div()
        .relative()
        .min_w_0()
        .overflow_hidden()
        .px_3()
        .py_2()
        .rounded_md()
        .border_1()
        .border_color(palette.outline)
        .bg(palette.surface)
        .text_color(palette.fg)
        .cursor_text()
        .child(line)
        .when(focused, |el| {
            el.child(
                div()
                    .absolute()
                    .left(px(4.))
                    .right(px(4.))
                    .bottom(px(0.5))
                    .h(px(2.))
                    .rounded_full()
                    .bg(palette.accent),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caret_positions_stay_on_utf8_boundaries() {
        assert_eq!(boundary("微软", 1), 0);
        assert_eq!(boundary("微软", 4), 3);
        assert_eq!(boundary("微软", 99), 6);
    }
}
