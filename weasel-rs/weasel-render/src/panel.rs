#![forbid(unsafe_code)]
//! Candidate-window presentation state and policies, independent of HWND.
use weasel_core::{
    Style,
    candidate::frame::{FrameLayout, PointerPoint},
    candidate::layout::{Extent, Rect},
};

const CARET_GAP: i32 = 6;
// QQ can refine either horizontal edge by two physical pixels after layout.
const CARET_HORIZONTAL_JITTER: u32 = 2;
const STICKY_RESET_DISTANCE: i32 = 50;

/// Both anchors are in the same physical coordinate space (including any
/// fixed caret gap). Compare against the last accepted, not last observed,
/// anchor so repeated tiny refinements cannot accumulate into drift.
pub fn small_caret_refinement(previous: Rect, candidate: Rect) -> bool {
    candidate.left.abs_diff(previous.left) <= CARET_HORIZONTAL_JITTER
        && candidate.right.abs_diff(previous.right) <= CARET_HORIZONTAL_JITTER
        && candidate.top.abs_diff(previous.top) < CARET_GAP as u32
        && candidate.bottom.abs_diff(previous.bottom) < CARET_GAP as u32
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveDecision {
    Ignore,
    RepositionAndRedraw,
    Reposition,
}
#[derive(Clone, Copy, Debug)]
pub struct MoveInput {
    pub caret: Rect,
    pub content_empty: bool,
    pub follow_cursor: bool,
    pub show_status_icon: bool,
    pub cursor: Option<PointerPoint>,
    pub icon_size: i32,
}
pub struct PanelState {
    // Physical input anchor (including the legacy caret gap), never a popup Y.
    input: Rect,
    positioned_y: Option<i32>,
    input_valid: bool,
    show_requested: bool,
    first_presented: bool,
    external_anchor_submitted: bool,
    sticky: bool,
    reversed: bool,
    generation: u64,
    last_size: Option<Extent>,
    last_cursor: PointerPoint,
}
impl Default for PanelState {
    fn default() -> Self {
        Self {
            input: Rect::default(),
            positioned_y: None,
            input_valid: false,
            show_requested: false,
            first_presented: false,
            external_anchor_submitted: false,
            sticky: false,
            reversed: false,
            generation: 0,
            last_size: None,
            last_cursor: PointerPoint { x: -1, y: -1 },
        }
    }
}
impl PanelState {
    /// Legacy position solver input. It may carry the last popup Y in the
    /// bottom field (even above the caret); it is not a physical rectangle.
    pub fn input_rect(&self) -> Rect {
        Rect {
            bottom: self.positioned_y.unwrap_or(self.input.bottom),
            ..self.input
        }
    }
    /// Actual caret/cursor anchor used for monitor lookup and wire snapshots.
    /// Window placement must never replace either edge of this rectangle.
    pub fn anchor_rect(&self) -> Rect {
        self.input
    }
    pub fn input_valid(&self) -> bool {
        self.input_valid
    }
    pub fn request_show(&mut self) {
        self.show_requested = true;
    }
    pub fn cancel_show(&mut self) {
        self.show_requested = false;
        self.first_presented = false;
        self.external_anchor_submitted = false;
    }
    pub fn mark_external_anchor_submitted(&mut self, submitted: bool) {
        self.external_anchor_submitted = submitted;
    }
    pub fn show_requested(&self) -> bool {
        self.show_requested
    }
    pub fn first_presented(&self) -> bool {
        self.first_presented
    }
    /// Only a requested, valid-anchor frame may reveal a TSF candidate HWND.
    /// A warm-up draw or stale callback after hide must never show it.
    pub fn reveal_after_present(&mut self) -> bool {
        if !self.show_requested || !self.input_valid || self.first_presented {
            return false;
        }
        self.first_presented = true;
        true
    }
    pub fn sticky(&self) -> bool {
        self.sticky
    }
    pub fn reversed(&self) -> bool {
        self.reversed
    }
    pub fn generation(&self) -> u64 {
        self.generation
    }
    pub fn next_revision(&mut self) -> u64 {
        self.generation = self.generation.wrapping_add(1);
        self.generation
    }
    pub fn reset_sticky(&mut self) {
        self.sticky = false;
    }
    pub fn set_cursor(&mut self, point: PointerPoint) {
        self.last_cursor = point;
    }
    pub fn cursor_changed(&mut self, point: PointerPoint) -> bool {
        if self.last_cursor == point {
            return false;
        }
        self.last_cursor = point;
        true
    }
    pub fn reset_window(&mut self) {
        // Keep the last location as a fallback for server status tips,
        // but it is never a valid anchor for a new TSF HWND.
        self.input_valid = false;
        self.cancel_show();
        self.reversed = false;
        self.reset_sticky();
        self.next_revision();
        self.last_size = None;
    }
    pub fn resize_needed(&self, size: Extent, client: Rect, ready: bool) -> bool {
        self.last_size != Some(size)
            || client.right - client.left != size.width
            || client.bottom - client.top != size.height
            || !ready
    }
    pub fn record_size(&mut self, size: Extent) {
        self.last_size = Some(size);
    }
    pub fn positioned(&mut self, sticky: bool, reversed: bool, y: i32) {
        self.sticky = sticky;
        self.reversed = reversed;
        self.positioned_y = Some(y);
    }
    pub fn move_to(&mut self, request: MoveInput) -> MoveDecision {
        self.move_with_anchor_policy(request, self.first_presented)
    }
    /// The renderer-owned window can already be visible while its ACK is
    /// queued. Once a valid anchor has been submitted, keep subsequent tiny
    /// refinements from racing that first frame. The renderer independently
    /// checks against its actual last presented anchor.
    pub fn move_external(&mut self, request: MoveInput) -> MoveDecision {
        self.move_with_anchor_policy(request, self.external_anchor_submitted)
    }
    fn move_with_anchor_policy(&mut self, request: MoveInput, filter: bool) -> MoveDecision {
        let caret = request.caret;
        let anchor = Rect {
            bottom: caret.bottom.saturating_add(CARET_GAP),
            ..caret
        };
        let reset = request.content_empty
            || caret.left.abs_diff(self.input.left) > STICKY_RESET_DISTANCE as u32
            || caret.top.abs_diff(self.input.top) > STICKY_RESET_DISTANCE as u32;
        let set_caret = |state: &mut Self| {
            state.input = anchor;
            state.input_valid = true;
            state.positioned_y = None;
        };
        if self.sticky && reset {
            self.reset_sticky();
            set_caret(self);
            return MoveDecision::RepositionAndRedraw;
        }
        if request.follow_cursor {
            let Some(cursor) = request.cursor else {
                return MoveDecision::Ignore;
            };
            self.input = Rect {
                left: cursor.x.saturating_sub(request.icon_size),
                top: cursor.y.saturating_sub(request.icon_size),
                right: cursor.x,
                bottom: cursor.y,
            };
            self.positioned_y = None;
            self.input_valid = true;
            return MoveDecision::RepositionAndRedraw;
        }
        // Compare actual caret coordinates in the same space. The retained
        // popup Y includes shadow/above-caret placement; it is not an anchor.
        // Before first presentation, always accept the host's latest extent.
        let small_caret_move = self.input_valid
            && filter
            && !request.content_empty
            && small_caret_refinement(self.input, anchor);
        if small_caret_move && !request.show_status_icon {
            return MoveDecision::Ignore;
        }
        set_caret(self);
        MoveDecision::Reposition
    }
}
/// Prefer the highlighted candidate hit rectangle, otherwise crop transparent
/// shadow padding from the full client rectangle. No clipboard or OS calls.
pub fn capture_region(
    style: &Style,
    layout: &FrameLayout,
    hit: Rect,
    point: PointerPoint,
    client: Rect,
    scale: f32,
) -> Rect {
    if point.x >= hit.left && point.x < hit.right && point.y >= hit.top && point.y < hit.bottom {
        return hit;
    }
    let v = &style.values;
    let scaled = |value: i32| (value as f32 * scale) as i32;
    let radius = scaled(v.shadow_radius);
    if v.shadow_color & 0xff00_0000 != 0 || radius == 0 {
        return client;
    }
    let gap = if v.shadow_offset_x == 0 && v.shadow_offset_y == 0 {
        2 * radius
    } else {
        radius + radius / 2
    };
    let x = layout.offset_x
        - (scaled(v.hilite_padding_x) + scaled(v.shadow_offset_x).abs() + gap
            - scaled(v.margin_x).abs())
        .max(0);
    let y = layout.offset_y
        - (scaled(v.hilite_padding_y) + scaled(v.shadow_offset_y).abs() + gap
            - scaled(v.margin_y).abs())
        .max(0);
    Rect {
        left: client.left + x,
        top: client.top + y,
        right: client.right - x,
        bottom: client.bottom - y,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn rect(x: i32, y: i32) -> Rect {
        Rect {
            left: x,
            top: y,
            right: x + 10,
            bottom: y + 10,
        }
    }
    fn request(caret: Rect) -> MoveInput {
        MoveInput {
            caret,
            content_empty: false,
            follow_cursor: false,
            show_status_icon: false,
            cursor: None,
            icon_size: 32,
        }
    }
    #[test]
    fn sticky_reset_and_small_caret_movement() {
        let mut state = PanelState::default();
        assert_eq!(
            state.move_to(request(rect(100, 100))),
            MoveDecision::Reposition
        );
        assert_eq!(state.input_rect().bottom, 116);
        state.request_show();
        assert!(state.reveal_after_present());
        assert_eq!(state.move_to(request(rect(100, 103))), MoveDecision::Ignore);
        state.positioned(true, true, 116);
        assert_eq!(
            state.move_to(request(rect(200, 100))),
            MoveDecision::RepositionAndRedraw
        );
        assert!(!state.sticky());
        assert!(state.reversed());
    }
    #[test]
    fn first_anchor_tracks_layout_then_filters_small_moves_in_caret_coordinates() {
        let mut state = PanelState::default();
        state.request_show();
        let start = rect(100, 100);
        let settled = rect(100, 99);
        assert_eq!(state.move_to(request(start)), MoveDecision::Reposition);
        // The host can refine the caret before the first image is visible.
        assert_eq!(state.move_to(request(settled)), MoveDecision::Reposition);
        assert_eq!(state.anchor_rect().top, 99);
        // Shadow offsets or above-caret placement can put the popup far from
        // the real caret. A tiny host adjustment must still be filtered.
        state.positioned(false, false, 72);
        assert!(state.reveal_after_present());
        for y in [98, 99, 100] {
            assert_eq!(state.move_to(request(rect(100, y))), MoveDecision::Ignore);
            assert_eq!(state.anchor_rect().top, 99);
            assert_eq!(state.input_rect().bottom, 72);
        }
        assert_eq!(
            state.move_to(request(rect(100, 110))),
            MoveDecision::Reposition
        );
        assert_eq!(state.anchor_rect().top, 110);
        state.positioned(false, false, 72);
        state.cancel_show();
        state.request_show();
        assert_eq!(
            state.move_to(request(rect(100, 109))),
            MoveDecision::Reposition
        );
        assert_eq!(state.anchor_rect().top, 109);
    }
    #[test]
    fn external_submission_filters_refinement_before_first_ack() {
        let mut state = PanelState::default();
        state.request_show();
        let start = rect(1790, 1368);
        let mut refined = start;
        refined.left -= 2;
        refined.right -= 2;
        assert_eq!(
            state.move_external(request(start)),
            MoveDecision::Reposition
        );
        // Before an accepted submission, a newer location remains useful.
        assert_eq!(
            state.move_external(request(refined)),
            MoveDecision::Reposition
        );
        assert_eq!(
            state.move_external(request(start)),
            MoveDecision::Reposition
        );
        state.mark_external_anchor_submitted(true);
        assert!(!state.first_presented());
        let accepted = state.anchor_rect();
        assert_eq!(state.move_external(request(refined)), MoveDecision::Ignore);
        let vertical = Rect {
            bottom: start.bottom - 2,
            ..start
        };
        assert_eq!(state.move_external(request(vertical)), MoveDecision::Ignore);
        assert_eq!(state.anchor_rect(), accepted);
        let moved = rect(1793, 1368);
        assert_eq!(
            state.move_external(request(moved)),
            MoveDecision::Reposition
        );
        assert!(state.reveal_after_present());
        state.cancel_show();
        state.request_show();
        assert_eq!(
            state.move_external(request(refined)),
            MoveDecision::Reposition
        );
        state.mark_external_anchor_submitted(true);
        state.mark_external_anchor_submitted(false);
        assert_eq!(
            state.move_external(request(start)),
            MoveDecision::Reposition
        );
    }

    #[test]
    fn qq_two_pixel_caret_refinement_does_not_move_visible_candidate() {
        // The real QQ ETW sequence had a 2px horizontal oscillation followed
        // by a 2px height refinement. The panel had already presented.
        let start = Rect {
            left: 420,
            top: 1364,
            right: 420,
            bottom: 1402,
        };
        let shifted = Rect {
            left: 418,
            right: 418,
            ..start
        };
        let settled = Rect {
            bottom: 1400,
            ..start
        };
        let mut state = PanelState::default();
        state.request_show();
        assert_eq!(state.move_to(request(start)), MoveDecision::Reposition);
        state.positioned(false, false, 1364);
        assert!(state.reveal_after_present());
        let anchor = state.anchor_rect();
        assert_eq!(state.move_to(request(shifted)), MoveDecision::Ignore);
        assert_eq!(state.anchor_rect(), anchor);
        assert_eq!(state.move_to(request(settled)), MoveDecision::Ignore);
        assert_eq!(state.anchor_rect(), anchor);
        assert_eq!(state.move_to(request(start)), MoveDecision::Ignore);
        assert_eq!(state.anchor_rect(), anchor);
        assert_eq!(state.input_rect().bottom, 1364);
        // The threshold is relative to the last accepted anchor. Genuine
        // horizontal movement still repositions instead of accumulating drift.
        let moved = Rect {
            left: 423,
            right: 423,
            ..start
        };
        assert_eq!(state.move_to(request(moved)), MoveDecision::Reposition);
        state.cancel_show();
        state.request_show();
        let new_anchor = Rect {
            left: 422,
            right: 422,
            ..start
        };
        assert_eq!(state.move_to(request(new_anchor)), MoveDecision::Reposition);
    }
    #[test]
    fn cursor_tip_requires_a_valid_cursor() {
        let mut state = PanelState::default();
        let mut r = request(rect(100, 100));
        r.follow_cursor = true;
        assert_eq!(state.move_to(r), MoveDecision::Ignore);
        r.cursor = Some(PointerPoint { x: 500, y: 400 });
        assert_eq!(state.move_to(r), MoveDecision::RepositionAndRedraw);
        assert_eq!(
            state.input_rect(),
            Rect {
                left: 468,
                top: 368,
                right: 500,
                bottom: 400
            }
        );
    }
    #[test]
    fn window_recreation_invalidates_cached_size_and_revision() {
        let mut state = PanelState::default();
        let size = Extent {
            width: 10,
            height: 10,
        };
        let old = state.next_revision();
        state.record_size(size);
        assert!(!state.resize_needed(size, rect(0, 0), true));
        state.reset_window();
        assert_ne!(old, state.generation());
        assert!(state.resize_needed(size, rect(0, 0), true));
        state.set_cursor(PointerPoint { x: 1, y: 2 });
        assert!(!state.cursor_changed(PointerPoint { x: 1, y: 2 }));
        assert!(state.cursor_changed(PointerPoint { x: 2, y: 2 }));
    }
    #[test]
    fn first_frame_requires_current_anchor_and_show_request() {
        let mut state = PanelState::default();
        state.request_show();
        assert!(!state.reveal_after_present());
        // Zero is a legal screen coordinate, validity is not a sentinel.
        state.move_to(request(rect(0, 0)));
        assert!(state.input_valid());
        assert!(state.reveal_after_present());
        assert!(!state.reveal_after_present());
        state.cancel_show();
        assert!(!state.reveal_after_present());
        state.reset_window();
        assert!(!state.input_valid());
        state.request_show();
        assert!(!state.reveal_after_present());
        state.move_to(request(rect(640, 480)));
        assert!(state.reveal_after_present());
    }
    #[test]
    fn physical_anchor_is_not_overwritten_by_popup_placement() {
        let mut state = PanelState::default();
        let caret = rect(-300, 100);
        state.move_to(request(caret));
        let anchor = state.anchor_rect();
        assert_eq!(anchor.bottom, caret.bottom + CARET_GAP);
        // Both above-caret placement and a shadow offset on a tiny caret can
        // make the legacy synthetic position rectangle inverted.
        for (sticky, y) in [(true, 20), (false, 99), (false, 150)] {
            state.positioned(sticky, sticky, y);
            assert_eq!(state.input_rect().bottom, y);
            assert_eq!(state.anchor_rect(), anchor);
            assert!(state.anchor_rect().top <= state.anchor_rect().bottom);
        }
        state.move_to(request(rect(-400, 200)));
        assert_eq!(state.anchor_rect(), state.input_rect());
        assert_eq!(state.anchor_rect().top, 200);
        let mut cursor = request(rect(0, 0));
        cursor.follow_cursor = true;
        cursor.cursor = Some(PointerPoint { x: -20, y: 50 });
        state.move_to(cursor);
        let cursor_anchor = state.anchor_rect();
        assert_eq!(cursor_anchor, state.input_rect());
        state.positioned(false, false, -20);
        assert_eq!(state.anchor_rect(), cursor_anchor);
        state.reset_window();
        assert!(!state.input_valid());
    }
    #[test]
    fn capture_prefers_hit_and_crops_only_transparent_shadow() {
        let mut style = Style::default();
        let layout = FrameLayout {
            offset_x: 10,
            offset_y: 10,
            ..Default::default()
        };
        let client = Rect {
            left: 0,
            top: 0,
            right: 100,
            bottom: 100,
        };
        let hit = rect(20, 20);
        style.values.shadow_radius = 4;
        style.values.margin_x = 8;
        style.values.margin_y = 8;
        assert_eq!(
            capture_region(
                &style,
                &layout,
                hit,
                PointerPoint { x: 25, y: 25 },
                client,
                1.0
            ),
            hit
        );
        assert_eq!(
            capture_region(
                &style,
                &layout,
                hit,
                PointerPoint { x: 0, y: 0 },
                client,
                1.0
            ),
            Rect {
                left: 10,
                top: 10,
                right: 90,
                bottom: 90
            }
        );
        style.values.shadow_color = 0xff00_0000;
        assert_eq!(
            capture_region(
                &style,
                &layout,
                hit,
                PointerPoint { x: 0, y: 0 },
                client,
                1.0
            ),
            client
        );
    }
}
