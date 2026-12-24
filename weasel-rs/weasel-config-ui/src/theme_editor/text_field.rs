use gpui::{
    App, Bounds, ContentMask, Div, ElementInputHandler, Entity, HitboxBehavior, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, TextAlign, TextRun, canvas, div, fill, point, px,
    size,
};

use super::*;

/// A single-line Fluent field. Selection decorates only the selected glyphs;
/// the caret is painted independently and never inserted into the value.
pub(super) struct InputVisual<'a> {
    pub edit: &'a TextEdit,
    pub focused: bool,
    pub caret_visible: bool,
    pub focus: &'a FocusHandle,
    pub view: Entity<ThemeEditor>,
}

#[derive(Clone, Copy)]
pub(super) enum PointerAction {
    Down {
        index: usize,
        extend: bool,
        clicks: usize,
    },
    Move {
        index: usize,
        dragging: bool,
    },
    Up,
}

pub(super) fn fluent_input(
    state: InputVisual<'_>,
    palette: &Palette,
    on_pointer: impl Fn(PointerAction, &mut Window, &mut App) -> bool + 'static,
) -> Div {
    // Preserve byte offsets even when a pre-existing value contains newlines.
    let text = state.edit.value().replace(['\r', '\n'], " ");
    let caret = state.edit.caret();
    let focused = state.focused;
    let selected = if focused {
        state.edit.selection()
    } else {
        caret..caret
    };
    let marked = state.edit.marked_range();
    let visible = focused && selected.is_empty() && (state.caret_visible || marked.is_some());
    let focus = state.focus.clone();
    let view = state.view;
    let fg = palette.fg;
    let on_accent = palette.on_accent;
    let selection = palette.accent;
    let len = text.len();
    let line = canvas(
        move |bounds, window, _| {
            let hit = window.insert_hitbox(bounds, HitboxBehavior::BlockMouseExceptScroll);
            let style = window.text_style();
            let mut runs = Vec::with_capacity(3);
            for (length, color) in [
                (selected.start, fg),
                (selected.len(), on_accent),
                (len - selected.end, fg),
            ] {
                if length > 0 {
                    runs.push(TextRun {
                        len: length,
                        font: style.font(),
                        color: color.into(),
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    });
                }
            }
            let shaped = if len == 0 {
                gpui::ShapedLine::default()
            } else {
                window.text_system().shape_line(
                    text.into(),
                    style.font_size.to_pixels(window.rem_size()),
                    &runs,
                    None,
                )
            };
            let cursor_x = shaped.x_for_index(caret);
            let offset = if focused {
                (cursor_x - (bounds.size.width - px(2.))).max(px(0.))
            } else {
                px(0.)
            };
            let selection_x = shaped.x_for_index(selected.start)..shaped.x_for_index(selected.end);
            let marked_x = marked
                .as_ref()
                .map(|range| shaped.x_for_index(range.start)..shaped.x_for_index(range.end));
            (hit, shaped, cursor_x, offset, selection_x, marked_x)
        },
        move |bounds, (hit, shaped, cursor_x, offset, selection_x, marked_x), window, cx| {
            let line_height = px(20.);
            let origin = point(
                bounds.left() - offset,
                bounds.top() + (bounds.size.height - line_height) * 0.5,
            );
            if focus.is_focused(window) {
                let text_bounds = Bounds::new(origin, size(bounds.size.width, line_height));
                window.handle_input(
                    &focus,
                    ElementInputHandler::new(text_bounds, view.clone()),
                    cx,
                );
                view.update(cx, |state, _| {
                    state.input_geometry = Some(native_input::InputGeometry {
                        line: shaped.clone(),
                        bounds: text_bounds,
                        clip: bounds,
                    });
                });
            }
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                if selection_x.end > selection_x.start {
                    window.paint_quad(fill(
                        Bounds::new(
                            point(origin.x + selection_x.start, origin.y),
                            size(selection_x.end - selection_x.start, line_height),
                        ),
                        selection,
                    ));
                }
                if len > 0 {
                    let _ = shaped.paint(origin, line_height, TextAlign::Left, None, window, cx);
                }
                if let Some(range) = marked_x {
                    window.paint_quad(fill(
                        Bounds::new(
                            point(origin.x + range.start, origin.y + line_height - px(1.)),
                            size(range.end - range.start, px(1.)),
                        ),
                        fg,
                    ));
                }
                if visible {
                    window.paint_quad(fill(
                        Bounds::new(
                            point(origin.x + cursor_x, origin.y + px(1.)),
                            size(px(1.5), line_height - px(2.)),
                        ),
                        fg,
                    ));
                }
            });
            // A drag is handled beyond the field's hitbox, like a native edit
            // control, until left-button release or capture loss.
            let hit_id = hit.id;
            let pointer = Rc::new(on_pointer);
            let down = pointer.clone();
            let click_line = shaped.clone();
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if phase.capture() && event.button == MouseButton::Left && hit_id.is_hovered(window)
                {
                    let index = click_line.closest_index_for_x(event.position.x - origin.x);
                    if down(
                        PointerAction::Down {
                            index,
                            extend: event.modifiers.shift,
                            clicks: event.click_count,
                        },
                        window,
                        cx,
                    ) {
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                }
            });
            let moving = pointer.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase.capture() {
                    let index = shaped.closest_index_for_x(event.position.x - origin.x);
                    if moving(
                        PointerAction::Move {
                            index,
                            dragging: event.dragging(),
                        },
                        window,
                        cx,
                    ) {
                        cx.stop_propagation();
                    }
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase.capture()
                    && event.button == MouseButton::Left
                    && pointer(PointerAction::Up, window, cx)
                {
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
