#![forbid(unsafe_code)]
//! Candidate panel placement in screen pixels. The host supplies the actual
//! window size, nearest monitor work area and current device DPI.
use crate::candidate::frame::CandidateFrame;
use crate::ffi::layout_bridge::generated::PointerPoint;
pub use crate::ffi::layout_bridge::generated::{PanelPosition, PanelPositionInput};

const BELOW_TO_ABOVE_GAP: i32 = 6;
const VERTICAL_LIST: i32 = 0;
const VERTICAL_TEXT: i32 = 2;
const ALPHA_MASK: u32 = 0xff00_0000;

pub fn position_panel(frame: &CandidateFrame, input: &PanelPositionInput) -> PanelPosition {
    let s = &frame.style().values;
    let layout = frame.layout();
    let scale = |value: i32| (value as f32 * input.dpi_scale) as i32;
    let radius = scale(s.shadow_radius);
    let shadow_x = scale(s.shadow_offset_x);
    let shadow_y = scale(s.shadow_offset_y);
    let transparent = s.shadow_color & ALPHA_MASK == 0;
    let (width, height) = (input.window.width, input.window.height);
    let (mut x, mut y) = (input.caret.left, input.caret.bottom);
    let mut reversed = input.reversed && !input.adjust;
    let mut sticky = input.sticky;
    if radius != 0 {
        x -= if shadow_x >= 0 || transparent {
            layout.offset_x
        } else {
            layout.offset_x / 2
        };
        if input.adjust {
            y -= if shadow_y > 0 || transparent {
                layout.offset_y
            } else {
                layout.offset_y / 2
            };
        }
    }
    if s.layout_type == VERTICAL_TEXT && !s.vertical_text_left_to_right {
        x += layout.offset_x - width;
        if shadow_x < 0 {
            x += layout.offset_x;
        }
    }
    // The lower bound wins for oversized panels, as in the native host.
    x = x
        .min(input.work_area.right - width)
        .max(input.work_area.left);
    if y > input.work_area.bottom - height || sticky {
        sticky = true;
        y = input.caret.top - height - BELOW_TO_ABOVE_GAP;
        if radius != 0 && shadow_y > 0 {
            y -= shadow_y;
        }
        reversed = s.vertical_auto_reverse && s.layout_type == VERTICAL_LIST;
        if radius > 0 {
            y += if shadow_y < 0 || transparent {
                layout.offset_y
            } else {
                layout.offset_y / 2
            };
        }
    }
    y = y.max(input.work_area.top);
    PanelPosition {
        origin: PointerPoint { x, y },
        sticky,
        reversed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Style,
        candidate::frame::{FrameContent, FrameLayout, FrameStatus, make_candidate_frame},
        candidate::layout::{Extent, Rect},
    };
    fn frame(style: Style) -> Box<CandidateFrame> {
        make_candidate_frame(
            FrameContent::default(),
            FrameStatus::default(),
            style,
            FrameLayout {
                offset_x: 20,
                offset_y: 16,
                ..Default::default()
            },
            1,
            1.0,
            false,
        )
    }
    fn input() -> PanelPositionInput {
        PanelPositionInput {
            caret: Rect {
                left: 30,
                top: 100,
                right: 32,
                bottom: 120,
            },
            work_area: Rect {
                left: -50,
                top: -10,
                right: 300,
                bottom: 280,
            },
            window: Extent {
                width: 100,
                height: 40,
            },
            dpi_scale: 1.0,
            adjust: true,
            sticky: false,
            reversed: false,
        }
    }
    #[test]
    fn below_and_above_with_shadow_and_sticky_reversal() {
        let mut style = Style::default();
        style.values.vertical_auto_reverse = true;
        style.values.shadow_radius = 5;
        style.values.shadow_offset_x = -2;
        style.values.shadow_offset_y = 3;
        style.values.shadow_color = 0x80000000;
        let mut i = input();
        let f = frame(style);
        assert_eq!(
            position_panel(&f, &i),
            PanelPosition {
                origin: PointerPoint { x: 20, y: 104 },
                sticky: false,
                reversed: false
            }
        );
        i.caret.top = 250;
        i.caret.bottom = 270;
        assert_eq!(
            position_panel(&f, &i),
            PanelPosition {
                origin: PointerPoint { x: 20, y: 209 },
                sticky: true,
                reversed: true
            }
        );
        i.caret.top = 100;
        i.caret.bottom = 120;
        i.sticky = true;
        assert_eq!(
            position_panel(&f, &i),
            PanelPosition {
                origin: PointerPoint { x: 20, y: 59 },
                sticky: true,
                reversed: true
            }
        );
    }
    #[test]
    fn oversized_and_right_to_left_use_nearest_monitor_bounds() {
        let mut style = Style::default();
        style.values.layout_type = VERTICAL_TEXT;
        let f = frame(style);
        let mut i = input();
        i.window.width = 600;
        i.window.height = 500;
        let p = position_panel(&f, &i);
        assert_eq!(p.origin, PointerPoint { x: -50, y: -10 });
        assert!(p.sticky);
        assert!(!p.reversed);
    }
    #[test]
    fn uses_live_device_scale_and_preserves_reversal_without_adjustment() {
        let mut style = Style::default();
        style.values.shadow_radius = 1;
        style.values.shadow_offset_x = -1;
        let f = frame(style);
        let mut i = input();
        i.adjust = false;
        i.reversed = true;
        i.dpi_scale = 0.5;
        let p = position_panel(&f, &i);
        assert_eq!(p.origin, PointerPoint { x: 30, y: 120 });
        assert!(p.reversed);
        i.adjust = true;
        i.dpi_scale = 2.0;
        let p = position_panel(&f, &i);
        assert_eq!(p.origin, PointerPoint { x: 10, y: 104 });
        assert!(!p.reversed);
    }
}
