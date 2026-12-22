use std::{cell::Cell, rc::Rc};

use gpui::{
    BorderStyle, Bounds, Context, HitboxBehavior, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, canvas, div, fill, linear_color_stop, linear_gradient, point, prelude::*, px,
    quad, rgba, size,
};

use crate::theme_editor::ThemeEditor;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Hsv {
    pub h: f32,
    pub s: f32,
    pub v: f32,
}

impl Hsv {
    pub fn from_abgr(value: u32, remembered_hue: f32) -> Self {
        let [r, g, b, _] = value.to_le_bytes().map(|v| f32::from(v) / 255.);
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let delta = max - min;
        let h = if delta == 0. {
            remembered_hue
        } else if max == r {
            ((g - b) / delta).rem_euclid(6.) / 6.
        } else if max == g {
            ((b - r) / delta + 2.) / 6.
        } else {
            ((r - g) / delta + 4.) / 6.
        };
        Self {
            h,
            s: if max == 0. { 0. } else { delta / max },
            v: max,
        }
    }

    pub fn abgr(self, alpha: u8) -> u32 {
        let chroma = self.v * self.s;
        let hue = self.h.rem_euclid(1.) * 6.;
        let x = chroma * (1. - (hue.rem_euclid(2.) - 1.).abs());
        let [r, g, b] = match hue as u8 {
            0 => [chroma, x, 0.],
            1 => [x, chroma, 0.],
            2 => [0., chroma, x],
            3 => [0., x, chroma],
            4 => [x, 0., chroma],
            _ => [chroma, 0., x],
        };
        let byte = |value: f32| ((value + self.v - chroma).clamp(0., 1.) * 255.).round() as u8;
        u32::from_le_bytes([byte(r), byte(g), byte(b), alpha])
    }
}

fn hue_color(h: f32) -> gpui::Rgba {
    rgba(u32::from_be_bytes(
        Hsv { h, s: 1., v: 1. }.abgr(255).to_le_bytes(),
    ))
}

#[derive(Clone, Copy)]
enum Plane {
    SaturationValue,
    Hue,
}

fn picker_plane(
    plane: Plane,
    hsv: Hsv,
    enabled: bool,
    drag: Rc<Cell<Option<usize>>>,
    cx: &Context<ThemeEditor>,
) -> impl IntoElement {
    let view = cx.weak_entity();
    let index = match plane {
        Plane::SaturationValue => 4,
        Plane::Hue => 5,
    };
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::BlockMouseExceptScroll),
        move |bounds, hit, window, _| {
            if bounds.size.width < px(12.) || bounds.size.height < px(12.) {
                return;
            }
            let marker = match plane {
                Plane::SaturationValue => {
                    window.paint_quad(fill(
                        bounds,
                        linear_gradient(
                            90.,
                            linear_color_stop(gpui::white(), 0.),
                            linear_color_stop(hue_color(hsv.h), 1.),
                        ),
                    ));
                    window.paint_quad(fill(
                        bounds,
                        linear_gradient(
                            180.,
                            linear_color_stop(rgba(0x00000000), 0.),
                            linear_color_stop(gpui::black(), 1.),
                        ),
                    ));
                    point(
                        bounds.origin.x + bounds.size.width * hsv.s,
                        bounds.origin.y + bounds.size.height * (1. - hsv.v),
                    )
                }
                Plane::Hue => {
                    let width = bounds.size.width / 6.;
                    for i in 0..6 {
                        let start = i as f32 / 6.;
                        let end = (i + 1) as f32 / 6.;
                        window.paint_quad(fill(
                            Bounds::new(
                                point(bounds.origin.x + width * i as f32, bounds.origin.y),
                                size(width, bounds.size.height),
                            ),
                            linear_gradient(
                                90.,
                                linear_color_stop(hue_color(start), 0.),
                                linear_color_stop(hue_color(end), 1.),
                            ),
                        ));
                    }
                    point(
                        bounds.origin.x + bounds.size.width * hsv.h,
                        bounds.origin.y + bounds.size.height * 0.5,
                    )
                }
            };
            let radius = px(6.);
            let center = point(
                marker.x.clamp(
                    bounds.origin.x + radius,
                    bounds.origin.x + bounds.size.width - radius,
                ),
                marker.y.clamp(
                    bounds.origin.y + radius,
                    bounds.origin.y + bounds.size.height - radius,
                ),
            );
            // Both outlines remain legible on white, black and saturated colors.
            for (r, outline) in [(radius, gpui::black()), (px(4.), gpui::white())] {
                window.paint_quad(quad(
                    Bounds::new(point(center.x - r, center.y - r), size(r * 2., r * 2.)),
                    r,
                    gpui::transparent_black(),
                    px(1.5),
                    outline,
                    BorderStyle::default(),
                ));
            }
            if !enabled {
                return;
            }
            let at = move |position: gpui::Point<gpui::Pixels>| {
                let w: f32 = bounds.size.width.into();
                let h: f32 = bounds.size.height.into();
                let x: f32 = (position.x - bounds.origin.x).into();
                let y: f32 = (position.y - bounds.origin.y).into();
                ((x / w.max(1.)).clamp(0., 1.), (y / h.max(1.)).clamp(0., 1.))
            };
            let hit_id = hit.id;
            let press = drag.clone();
            let first = view.clone();
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if phase.capture() && event.button == MouseButton::Left && hit_id.is_hovered(window)
                {
                    press.set(Some(index));
                    let (x, y) = at(event.position);
                    let _ = first.update(cx, |state, cx| state.pick_color(index, x, y, cx));
                    window.prevent_default();
                    cx.stop_propagation();
                }
            });
            let moving = drag.clone();
            let next = view.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase.capture() && moving.get() == Some(index) {
                    if event.dragging() {
                        let (x, y) = at(event.position);
                        let _ = next.update(cx, |state, cx| state.pick_color(index, x, y, cx));
                        cx.stop_propagation();
                    } else {
                        moving.set(None);
                    }
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase.capture() && event.button == MouseButton::Left && drag.get() == Some(index)
                {
                    drag.set(None);
                    cx.stop_propagation();
                }
            });
        },
    )
    .w_full()
    .h(px(match plane {
        Plane::SaturationValue => 96.,
        Plane::Hue => 16.,
    }))
}

pub(crate) fn color_picker(
    hsv: Hsv,
    enabled: bool,
    drag: Rc<Cell<Option<usize>>>,
    cx: &Context<ThemeEditor>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(picker_plane(
            Plane::SaturationValue,
            hsv,
            enabled,
            drag.clone(),
            cx,
        ))
        .child(picker_plane(Plane::Hue, hsv, enabled, drag, cx))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsv_roundtrip_preserves_rgb_and_alpha() {
        for value in [
            0xff000000, 0x80ffffff, 0x10234567, 0x80ff0000, 0x8000ff00, 0x800000ff,
        ] {
            assert_eq!(
                Hsv::from_abgr(value, 0.3).abgr(value.to_le_bytes()[3]),
                value
            );
        }
    }

    #[test]
    fn achromatic_colors_retain_the_selected_hue() {
        let mut hsv = Hsv::from_abgr(0xff808080, 2. / 3.);
        assert_eq!(hsv.h, 2. / 3.);
        hsv.s = 1.;
        hsv.v = 1.;
        assert_eq!(hsv.abgr(0x55), 0x55ff0000);
    }
}
