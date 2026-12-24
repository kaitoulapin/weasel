use gpui::{
    AnyElement, BorderStyle, Bounds, ElementId, HitboxBehavior, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Rgba, ScrollHandle, canvas, div, point, prelude::*, px,
    quad, size, transparent_black,
};
use std::{cell::Cell, rc::Rc};

use crate::appearance::Palette;

const GUTTER: f32 = 12.0;

/// Keeps one scroll position per settings page. GPUI owns the actual scrolling;
/// this control only renders its position and forwards pointer input.
#[derive(Default)]
pub(crate) struct Scrollbar {
    handle: ScrollHandle,
    grab: Rc<Cell<Option<f32>>>,
}

impl Scrollbar {
    pub(crate) fn view(
        &self,
        id: impl Into<ElementId>,
        content: AnyElement,
        palette: &Palette,
        page_inset: Pixels,
    ) -> AnyElement {
        // Put the rail near the client edge, leaving the content width unchanged.
        let margin = page_inset - px(2.0);
        let measured = self.handle.clone();
        let handle = self.handle.clone();
        let grab = self.grab.clone();
        let (track_color, thumb_color, active_color) = (palette.outline, palette.muted, palette.fg);
        let rail = canvas(
            move |bounds, window, _| {
                // This sibling is prepainted after the scrolling div, so its
                // handle has the current frame's dimensions and clamped offset.
                let metrics = Metrics::new(
                    bounds.size.height.into(),
                    measured.max_offset().y.into(),
                    (-measured.offset().y).into(),
                )?;
                let hit = window.insert_hitbox(bounds, HitboxBehavior::BlockMouseExceptScroll);
                Some((metrics, hit))
            },
            move |bounds, painted, window, _| {
                let Some((metrics, hit)) = painted else {
                    grab.set(None);
                    return;
                };
                let hovered = hit.is_hovered(window);
                let active = hovered || grab.get().is_some();
                let center = bounds.origin.x + bounds.size.width * 0.5;
                if active {
                    paint_pill(
                        window,
                        center,
                        bounds.origin.y,
                        bounds.size.height,
                        8.0,
                        track_color,
                    );
                }
                paint_pill(
                    window,
                    center,
                    bounds.origin.y + px(metrics.top),
                    px(metrics.thumb),
                    if active { 8.0 } else { 4.0 },
                    if active { active_color } else { thumb_color },
                );

                let origin = bounds.origin.y;
                let press_grab = grab.clone();
                let press_handle = handle.clone();
                let hit_id = hit.id;
                window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                    if !phase.capture()
                        || event.button != MouseButton::Left
                        || !hit_id.is_hovered(window)
                    {
                        return;
                    }
                    let y: f32 = (event.position.y - origin).into();
                    let anchor = metrics.grab_at(y);
                    press_grab.set(Some(anchor));
                    press_handle.set_offset(point(px(0.0), metrics.offset_at(y, anchor)));
                    window.prevent_default();
                    cx.stop_propagation();
                    window.refresh();
                });
                let move_grab = grab.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if !phase.capture() {
                        return;
                    }
                    if let Some(anchor) = move_grab.get() {
                        if event.dragging() {
                            let y = (event.position.y - origin).into();
                            handle.set_offset(point(px(0.0), metrics.offset_at(y, anchor)));
                            cx.stop_propagation();
                        } else {
                            // Recover gracefully if capture was lost before mouse-up.
                            move_grab.set(None);
                        }
                        window.refresh();
                    } else if hovered != hit_id.is_hovered(window) {
                        window.refresh();
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    if phase.capture() && event.button == MouseButton::Left && grab.take().is_some()
                    {
                        cx.stop_propagation();
                        window.refresh();
                    }
                });
            },
        )
        .absolute()
        .top_0()
        .bottom_0()
        .right_0()
        .w(px(GUTTER));

        div()
            .relative()
            // Extend the viewport into the page margin by the same amount
            // reserved for the rail, keeping the cards aligned with the header.
            .mr(-margin)
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .id(id)
                    .flex_1()
                    .min_h_0()
                    .overflow_x_hidden()
                    .overflow_y_scroll()
                    .pr(margin)
                    .track_scroll(&self.handle)
                    .child(content),
            )
            .child(rail)
            .into_any_element()
    }
}

fn paint_pill(
    window: &mut gpui::Window,
    center: Pixels,
    y: Pixels,
    height: Pixels,
    width: f32,
    color: Rgba,
) {
    let bounds = Bounds::new(point(center - px(width * 0.5), y), size(px(width), height));
    window.paint_quad(quad(
        bounds,
        px(width * 0.5),
        color,
        px(0.0),
        transparent_black(),
        BorderStyle::default(),
    ));
}

#[derive(Debug, Clone, Copy)]
struct Metrics {
    range: f32,
    thumb: f32,
    travel: f32,
    top: f32,
}

impl Metrics {
    fn new(height: f32, range: f32, scrolled: f32) -> Option<Self> {
        if height <= 0.0 || range <= 0.0 {
            return None;
        }
        let thumb = (height * (height / (height + range))).max(24.0_f32.min(height * 0.5));
        let travel = height - thumb;
        (travel > 0.0).then(|| Self {
            range,
            thumb,
            travel,
            top: travel * (scrolled / range).clamp(0.0, 1.0),
        })
    }

    fn grab_at(self, y: f32) -> f32 {
        let anchor = y - self.top;
        if (0.0..=self.thumb).contains(&anchor) {
            anchor
        } else {
            // Clicking the rail moves the thumb under the pointer.
            self.thumb * 0.5
        }
    }

    fn offset_at(self, y: f32, anchor: f32) -> Pixels {
        px(-self.range * ((y - anchor) / self.travel).clamp(0.0, 1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rail_is_hidden_when_content_fits() {
        assert!(Metrics::new(200.0, 0.0, 0.0).is_none());
        assert!(Metrics::new(0.0, 300.0, 0.0).is_none());
    }

    #[test]
    fn dragging_the_thumb_preserves_the_grab_point_and_reaches_both_ends() {
        let bar = Metrics::new(200.0, 600.0, 300.0).unwrap();
        assert_eq!(bar.thumb, 50.0);
        assert_eq!(bar.top, 75.0);
        let anchor = bar.grab_at(90.0);
        assert_eq!(anchor, 15.0);
        assert_eq!(bar.offset_at(90.0, anchor), px(-300.0));
        assert_eq!(bar.offset_at(-100.0, anchor), px(0.0));
        assert_eq!(bar.offset_at(600.0, anchor), px(-600.0));
    }

    #[test]
    fn rail_clicks_center_the_thumb_and_long_lists_keep_it_grabbable() {
        let bar = Metrics::new(200.0, 5_000.0, 0.0).unwrap();
        assert_eq!(bar.thumb, 24.0);
        let center = bar.thumb * 0.5 + bar.travel * 0.5;
        assert_eq!(bar.grab_at(center), 12.0);
        assert_eq!(bar.offset_at(center, bar.grab_at(center)), px(-2_500.0));
        assert!(Metrics::new(12.0, 5_000.0, 0.0).unwrap().travel > 0.0);
    }
}
