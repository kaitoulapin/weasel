#![forbid(unsafe_code)]
//! Backend-independent candidate snapshots and pointer interaction.
//! A frame contains owned Unicode data, style and measured geometry. Sharing
//! uses an Arc; neither a callback nor a native graphics handle can enter it.

pub use crate::ffi::layout_bridge::generated::{
    CandidateAction, CandidateEvent, FrameAttribute, FrameCandidateGeometry, FrameContent,
    FrameLayout, FramePresentation, FrameRange, FrameStatus, FrameText, FrameTextGeometry,
    HoverDecision, PointerPoint,
};
use crate::{Style, candidate::layout::Rect};
use std::sync::Arc;

impl Default for FrameRange {
    fn default() -> Self {
        Self {
            start: 0,
            end: 0,
            cursor: -1,
        }
    }
}

impl FrameText {
    fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
}

impl FrameContent {
    pub fn is_empty(&self) -> bool {
        self.preedit.is_empty() && self.auxiliary.is_empty() && self.candidates.is_empty()
    }

    /// Highlight is presentation state, not an identity of the candidate page.
    fn same_page(&self, other: &Self) -> bool {
        self.preedit == other.preedit && self.same_menu(other)
    }

    /// The highlighted candidate may supply a different preedit (including
    /// segmentation and cursor attributes). The menu itself must be identical.
    fn same_menu(&self, other: &Self) -> bool {
        self.auxiliary == other.auxiliary
            && self.current_page == other.current_page
            && self.total_pages == other.total_pages
            && self.last_page == other.last_page
            && self.candidates == other.candidates
            && self.labels == other.labels
            && self.comments == other.comments
    }
}

impl PointerPoint {
    fn inside(self, rect: Rect) -> bool {
        self.x >= rect.left && self.x < rect.right && self.y >= rect.top && self.y < rect.bottom
    }
}

fn scaled(value: i32, scale: f32) -> i32 {
    (value as f32 * scale) as i32
}

fn should_hide(
    content: &FrameContent,
    status: &FrameStatus,
    style: &Style,
    in_server: bool,
    scale: f32,
) -> bool {
    let show_icon = status.ascii_mode || !status.composing || !content.auxiliary.is_empty();
    let show_tips = in_server
        && ((!content.auxiliary.is_empty()
            && content.candidates.is_empty()
            && content.preedit.is_empty())
            || (content.is_empty() && show_icon));
    // UTF-16 code units are retained exactly, even for an unpaired surrogate.
    let schema_menu = status
        .schema_id
        .iter()
        .copied()
        .eq(".default".encode_utf16());
    let negative_margin =
        scaled(style.values.margin_x, scale) < 0 || scaled(style.values.margin_y, scale) < 0;
    (style.values.inline_preedit && content.candidates.is_empty() && !show_tips)
        || (negative_margin && !show_tips && !schema_menu)
}

pub fn project_presentation(
    content: &FrameContent,
    layout: &FrameLayout,
    style: &Style,
    scale: f32,
    reversed: bool,
) -> FramePresentation {
    let mut result = FramePresentation {
        candidates: Vec::with_capacity(layout.candidates.len()),
        hits: Vec::with_capacity(layout.candidates.len()),
        previous_page: layout.previous_page,
        next_page: layout.next_page,
        ..Default::default()
    };
    let padx = scaled(style.values.hilite_padding_x, scale);
    let pady = scaled(style.values.hilite_padding_y, scale);
    let mut first_offset = 0;
    let mut spacing = 0;
    if reversed && let Some(last) = layout.candidates.last() {
        let last_bottom = last.bounds.bottom;
        let has_preedit = !layout.inline_preedit && !content.preedit.is_empty();
        let has_aux = !content.auxiliary.is_empty();
        result.preedit = if has_preedit {
            last_bottom - layout.preedit.bounds.bottom
        } else {
            0
        };
        result.auxiliary = if has_aux {
            last_bottom - layout.auxiliary.bounds.bottom
        } else {
            0
        };
        let base_gap = if has_aux {
            layout.auxiliary.bounds.bottom - layout.auxiliary.bounds.top
                + scaled(style.values.spacing, scale)
        } else if has_preedit {
            layout.preedit.bounds.bottom - layout.preedit.bounds.top
                + scaled(style.values.spacing, scale)
        } else {
            0
        };
        first_offset = last_bottom - base_gap;
        spacing = scaled(style.values.candidate_spacing, scale);
        result.previous_page.translate(0, result.preedit);
        result.next_page.translate(0, result.preedit);
    }
    let mut top = first_offset;
    for item in &layout.candidates {
        let offset = if reversed {
            top - item.bounds.bottom
        } else {
            0
        };
        let rect = item.bounds;
        result.candidates.push(offset);
        result.hits.push(Rect {
            left: rect.left - padx,
            top: rect.top + offset - pady,
            right: rect.right + padx,
            bottom: rect.bottom + offset + pady,
        });
        top = rect.top + offset - spacing;
    }
    result
}

struct Snapshot {
    content: FrameContent,
    status: FrameStatus,
    style: Arc<Style>,
    layout: FrameLayout,
    revision: u64,
    dpi_scale: f32,
    hidden: bool,
    normal: FramePresentation,
    reversed: FramePresentation,
}

impl Snapshot {
    fn same_candidate_page(&self, other: &Self) -> bool {
        self.same_context(other) && self.content.same_page(&other.content)
    }

    fn same_context(&self, other: &Self) -> bool {
        self.status.schema_id == other.status.schema_id
            && self.status.composing == other.status.composing
            && self.status.ascii_mode == other.status.ascii_mode
            && self.status.disabled == other.status.disabled
    }

    fn acknowledges_highlight(&self, next: &Self, index: usize) -> bool {
        !self.hidden
            && !next.hidden
            && self.same_context(next)
            && self.content.same_menu(&next.content)
            && usize::try_from(self.content.highlighted).ok() != Some(index)
            && usize::try_from(next.content.highlighted).ok() == Some(index)
    }

    fn same_hit_geometry(&self, other: &Self) -> bool {
        self.same_candidate_page(other) && self.same_layout_geometry(other)
    }

    fn same_layout_geometry(&self, other: &Self) -> bool {
        let (a, b) = (&self.layout, &other.layout);
        !self.hidden
            && !other.hidden
            && self.dpi_scale == other.dpi_scale
            && (Arc::ptr_eq(&self.style, &other.style) || self.style == other.style)
            && a.inline_preedit == b.inline_preedit
            && a.size == b.size
            && a.preedit.bounds == b.preedit.bounds
            && a.auxiliary.bounds == b.auxiliary.bounds
            && a.previous_page == b.previous_page
            && a.next_page == b.next_page
            && a.candidates.len() == b.candidates.len()
            && a.candidates
                .iter()
                .zip(&b.candidates)
                .all(|(a, b)| a.bounds == b.bounds)
    }

    fn accepts(&self, event: CandidateEvent) -> bool {
        if self.hidden || event.revision != self.revision {
            return false;
        }
        match event.action {
            CandidateAction::Select | CandidateAction::Highlight => {
                event.index < self.layout.candidates.len()
            }
            CandidateAction::PreviousPage => self.content.current_page != 0,
            CandidateAction::NextPage => !self.content.last_page,
            CandidateAction::ScrollUp | CandidateAction::ScrollDown => true,
            _ => false,
        }
    }

    fn event(&self, action: CandidateAction, index: usize) -> CandidateEvent {
        CandidateEvent {
            revision: self.revision,
            action,
            index,
        }
    }

    fn presentation(&self, reversed: bool) -> &FramePresentation {
        if reversed {
            &self.reversed
        } else {
            &self.normal
        }
    }
}

/// Immutable owner shared between the native projection and the interaction
/// controller. A future renderer can borrow the Rust-native fields directly.
#[derive(Clone)]
pub struct CandidateFrame(Arc<Snapshot>);

pub fn make_candidate_frame(
    content: FrameContent,
    status: FrameStatus,
    style: Style,
    layout: FrameLayout,
    revision: u64,
    scale: f32,
    in_server: bool,
) -> Box<CandidateFrame> {
    make_frame(
        content,
        status,
        Arc::new(style),
        layout,
        revision,
        scale,
        in_server,
    )
}

/// The native source adapter has checked that the UIStyle value is unchanged.
/// Reuse the owned style across candidate updates rather than copying its
/// strings across CXX on every key.
pub fn make_candidate_frame_reusing_style(
    content: FrameContent,
    status: FrameStatus,
    previous: &CandidateFrame,
    layout: FrameLayout,
    revision: u64,
    scale: f32,
    in_server: bool,
) -> Box<CandidateFrame> {
    make_frame(
        content,
        status,
        Arc::clone(&previous.0.style),
        layout,
        revision,
        scale,
        in_server,
    )
}

fn make_frame(
    content: FrameContent,
    status: FrameStatus,
    style: Arc<Style>,
    layout: FrameLayout,
    revision: u64,
    scale: f32,
    in_server: bool,
) -> Box<CandidateFrame> {
    let hidden = should_hide(&content, &status, &style, in_server, scale);
    let normal = project_presentation(&content, &layout, &style, scale, false);
    let reversed = project_presentation(&content, &layout, &style, scale, true);
    Box::new(CandidateFrame(Arc::new(Snapshot {
        content,
        status,
        style,
        layout,
        revision,
        dpi_scale: scale,
        hidden,
        normal,
        reversed,
    })))
}

impl CandidateFrame {
    pub fn content(&self) -> &FrameContent {
        &self.0.content
    }
    pub fn status(&self) -> &FrameStatus {
        &self.0.status
    }
    pub fn style(&self) -> &Style {
        &self.0.style
    }
    pub fn layout(&self) -> &FrameLayout {
        &self.0.layout
    }
    pub fn revision(&self) -> u64 {
        self.0.revision
    }
    pub fn hidden(&self) -> bool {
        self.0.hidden
    }
    pub fn dpi_scale(&self) -> f32 {
        self.0.dpi_scale
    }
    pub fn presentation(&self, reversed: bool) -> &FramePresentation {
        self.0.presentation(reversed)
    }
    pub fn same_candidate_page(&self, other: &Self) -> bool {
        self.0.same_candidate_page(&other.0)
    }
    pub fn same_hit_geometry(&self, other: &Self) -> bool {
        self.0.same_hit_geometry(&other.0)
    }
    pub fn accepts_event(&self, event: CandidateEvent) -> bool {
        self.0.accepts(event)
    }
}

impl CandidateEvent {
    fn none() -> Self {
        Self {
            revision: 0,
            action: CandidateAction::None,
            index: 0,
        }
    }
}

struct Presented {
    frame: Arc<Snapshot>,
    reversed: bool,
}

struct Pressed {
    frame: Arc<Snapshot>,
    // The original hit snapshot is admissible until a matching highlight
    // acknowledgement has actually been painted.
    before_highlight: Option<Arc<Snapshot>>,
    awaiting_highlight: bool,
    index: usize,
    animate: bool,
}

/// Transient visual feedback must never change the authoritative input frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CandidateFeedback {
    pub hover_index: i32,
    pub highlighted_override: i32,
    pub bar_scale: f32,
}
impl Default for CandidateFeedback {
    fn default() -> Self {
        Self {
            hover_index: -1,
            highlighted_override: -1,
            bar_scale: 1.0,
        }
    }
}

/// State is local to one candidate window. No HWND or callback is held here.
/// Each method returns an action value before native callbacks can re-enter.
pub struct InteractionState {
    current: Option<Arc<Snapshot>>,
    shown: Option<Presented>,
    pressed: Option<Pressed>,
    hover_index: i32,
}

impl Default for InteractionState {
    fn default() -> Self {
        Self {
            current: None,
            shown: None,
            pressed: None,
            hover_index: -1,
        }
    }
}

pub fn new_interaction() -> Box<InteractionState> {
    Box::default()
}

impl InteractionState {
    /// Publish a frame. True means a pending click was invalidated.
    pub fn publish(&mut self, frame: &CandidateFrame) -> bool {
        let cancel = self.pressed.as_mut().is_some_and(|press| {
            if press.awaiting_highlight && press.frame.acknowledges_highlight(&frame.0, press.index)
            {
                press.before_highlight = Some(Arc::clone(&press.frame));
                press.frame = Arc::clone(&frame.0);
                press.awaiting_highlight = false;
                false
            } else {
                !press.frame.same_candidate_page(&frame.0)
            }
        });
        if cancel {
            self.cancel_press();
        }
        self.current = Some(Arc::clone(&frame.0));
        cancel
    }

    pub fn clear_current(&mut self) {
        self.current = None;
        self.cancel_press();
    }

    pub fn unpresented(&mut self) {
        self.shown = None;
        self.cancel_press();
    }

    pub fn presented(&mut self, frame: &CandidateFrame, reversed: bool) {
        self.shown = Some(Presented {
            frame: Arc::clone(&frame.0),
            reversed,
        });
    }

    fn interactive(&self, reversed: bool) -> Option<&Arc<Snapshot>> {
        let current = self.current.as_ref()?;
        let shown = self.shown.as_ref()?;
        (!current.hidden
            && reversed == shown.reversed
            && (Arc::ptr_eq(current, &shown.frame) || current.same_hit_geometry(&shown.frame)))
        .then_some(current)
    }

    pub fn can_interact(&self, reversed: bool) -> bool {
        self.interactive(reversed).is_some()
    }
    pub fn cancel_press(&mut self) {
        self.pressed = None;
    }
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    pub fn reset_hover(&mut self) {
        self.hover_index = -1;
    }
    pub fn feedback(&self) -> CandidateFeedback {
        CandidateFeedback {
            hover_index: self.hover_index(),
            highlighted_override: self.pressed_index(),
            bar_scale: self.bar_scale(),
        }
    }
    pub fn hover_index(&self) -> i32 {
        if self.pressed.is_some() {
            -1
        } else {
            self.hover_index
        }
    }
    pub fn pressed_index(&self) -> i32 {
        self.pressed
            .as_ref()
            .and_then(|p| i32::try_from(p.index).ok())
            .unwrap_or(-1)
    }
    pub fn bar_scale(&self) -> f32 {
        if self.pressed.as_ref().is_some_and(|p| p.animate) {
            0.8
        } else {
            1.0
        }
    }
    /// The original timer restores the marker size but does not release the
    /// mouse or cancel the recorded click.
    pub fn end_press_animation(&mut self) {
        if let Some(pressed) = &mut self.pressed {
            pressed.animate = false;
        }
    }
    pub fn has_press(&self) -> bool {
        self.pressed.is_some()
    }
    pub fn accepts(&self, event: CandidateEvent) -> bool {
        self.current
            .as_ref()
            .is_some_and(|frame| frame.accepts(event))
    }

    pub fn press(&mut self, revision: u64, point: PointerPoint, reversed: bool) -> CandidateEvent {
        self.cancel_press();
        let Some(frame) = self
            .interactive(reversed)
            .filter(|frame| frame.revision == revision)
            .cloned()
        else {
            return CandidateEvent::none();
        };
        let geometry = frame.presentation(reversed);
        if geometry.hits.is_empty() {
            return CandidateEvent::none();
        }
        let style = &frame.style.values;
        if !style.inline_preedit
            && style.prevpage_color >> 24 != 0
            && style.nextpage_color >> 24 != 0
        {
            if frame.content.current_page != 0 && point.inside(geometry.previous_page) {
                return frame.event(CandidateAction::PreviousPage, 0);
            }
            if !frame.content.last_page && point.inside(geometry.next_page) {
                return frame.event(CandidateAction::NextPage, 0);
            }
        }
        let Some(index) = geometry.hits.iter().position(|rect| point.inside(*rect)) else {
            return CandidateEvent::none();
        };
        // Request real engine highlight immediately, but retain the clicked
        // index separately: a delayed highlight reply must not consume mouse-up.
        self.reset_hover();
        let event = if usize::try_from(frame.content.highlighted).ok() == Some(index) {
            CandidateEvent::none()
        } else {
            frame.event(CandidateAction::Highlight, index)
        };
        self.pressed = Some(Pressed {
            frame,
            before_highlight: None,
            awaiting_highlight: event.action == CandidateAction::Highlight,
            index,
            animate: true,
        });
        event
    }

    pub fn release(&mut self, point: PointerPoint, reversed: bool) -> CandidateEvent {
        let Some(pressed) = self.pressed.take() else {
            return CandidateEvent::none();
        };
        let Some(frame) = self.current.as_ref() else {
            return CandidateEvent::none();
        };
        // Preserve release across the expected highlight acknowledgement,
        // even if the displayed preedit changed. Never hit-test an unpainted
        // layout: an old visible frame is admissible only with equal geometry.
        let interactive = self.interactive(reversed).is_some()
            || pressed.before_highlight.as_ref().is_some_and(|before| {
                self.shown.as_ref().is_some_and(|shown| {
                    shown.reversed == reversed
                        && before.same_hit_geometry(&shown.frame)
                        && frame.same_layout_geometry(&shown.frame)
                })
            });
        if interactive
            && pressed.frame.same_candidate_page(frame)
            && frame
                .presentation(reversed)
                .hits
                .get(pressed.index)
                .is_some_and(|rect| point.inside(*rect))
        {
            frame.event(CandidateAction::Select, pressed.index)
        } else {
            CandidateEvent::none()
        }
    }

    pub fn hover(&mut self, point: PointerPoint, reversed: bool) -> HoverDecision {
        let no_change = HoverDecision {
            event: CandidateEvent::none(),
            redraw: false,
        };
        if self.pressed.is_some() {
            return no_change;
        }
        let Some(frame) = self.interactive(reversed).cloned() else {
            return no_change;
        };
        // Legacy UIStyle hover discriminants: None=0, SemiHilite=1, Hilite=2.
        const NONE: i32 = 0;
        const SEMI_HILITE: i32 = 1;
        const HILITE: i32 = 2;
        let kind = frame.style.values.hover_type;
        if kind == NONE {
            return no_change;
        }
        let mut hovered = false;
        let mut redraw = false;
        for (index, rect) in frame.presentation(reversed).hits.iter().enumerate() {
            if !point.inside(*rect) {
                continue;
            }
            hovered = true;
            let Ok(index_i32) = i32::try_from(index) else {
                continue;
            };
            if index_i32 != frame.content.highlighted {
                if kind == HILITE {
                    return HoverDecision {
                        event: frame.event(CandidateAction::Highlight, index),
                        redraw,
                    };
                } else if kind == SEMI_HILITE && self.hover_index != index_i32 {
                    self.hover_index = index_i32;
                    redraw = true;
                }
            } else if kind == SEMI_HILITE && self.hover_index != -1 {
                self.hover_index = -1;
                redraw = true;
            }
        }
        if !hovered && self.hover_index >= 0 {
            self.hover_index = -1;
            redraw = true;
        }
        HoverDecision {
            event: CandidateEvent::none(),
            redraw,
        }
    }

    pub fn scroll(&self, delta: i32, reversed: bool) -> CandidateEvent {
        let Some(frame) = self.interactive(reversed) else {
            return CandidateEvent::none();
        };
        match delta.cmp(&0) {
            std::cmp::Ordering::Less => frame.event(CandidateAction::ScrollDown, 0),
            std::cmp::Ordering::Greater => frame.event(CandidateAction::ScrollUp, 0),
            std::cmp::Ordering::Equal => CandidateEvent::none(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::candidate::layout::Extent;

    #[derive(Clone)]
    struct Fixture {
        content: FrameContent,
        status: FrameStatus,
        style: Style,
        layout: FrameLayout,
        revision: u64,
        scale: f32,
        in_server: bool,
    }

    impl Default for Fixture {
        fn default() -> Self {
            let mut style = Style::default();
            style.values.spacing = 4;
            style.values.candidate_spacing = 3;
            style.values.hilite_padding_x = 2;
            style.values.hilite_padding_y = 1;
            style.values.hover_type = 1;
            style.values.prevpage_color = 0xff000000;
            style.values.nextpage_color = 0xff000000;
            let text = |value: &str| FrameText {
                text: value.encode_utf16().collect(),
                attributes: Vec::new(),
            };
            Self {
                content: FrameContent {
                    preedit: text("abc"),
                    candidates: vec![text("一"), text("📚")],
                    labels: vec![text("1"), text("2")],
                    comments: vec![text(""), text("note")],
                    ..Default::default()
                },
                status: FrameStatus {
                    composing: true,
                    schema_id: "fixture".encode_utf16().collect(),
                    ..Default::default()
                },
                style,
                layout: FrameLayout {
                    size: Extent {
                        width: 80,
                        height: 50,
                    },
                    preedit: FrameTextGeometry {
                        bounds: Rect {
                            left: 10,
                            top: 5,
                            right: 60,
                            bottom: 15,
                        },
                        ..Default::default()
                    },
                    previous_page: Rect {
                        left: 63,
                        top: 5,
                        right: 70,
                        bottom: 15,
                    },
                    next_page: Rect {
                        left: 71,
                        top: 5,
                        right: 78,
                        bottom: 15,
                    },
                    candidates: vec![
                        FrameCandidateGeometry {
                            bounds: Rect {
                                left: 10,
                                top: 19,
                                right: 60,
                                bottom: 29,
                            },
                            ..Default::default()
                        },
                        FrameCandidateGeometry {
                            bounds: Rect {
                                left: 10,
                                top: 32,
                                right: 60,
                                bottom: 42,
                            },
                            ..Default::default()
                        },
                    ],
                    ..Default::default()
                },
                revision: 7,
                scale: 1.0,
                in_server: false,
            }
        }
    }

    impl Fixture {
        fn frame(&self) -> Box<CandidateFrame> {
            make_candidate_frame(
                self.content.clone(),
                self.status.clone(),
                self.style.clone(),
                self.layout.clone(),
                self.revision,
                self.scale,
                self.in_server,
            )
        }
    }

    fn point(x: i32, y: i32) -> PointerPoint {
        PointerPoint { x, y }
    }
    fn first() -> PointerPoint {
        point(15, 23)
    }
    fn second() -> PointerPoint {
        point(15, 37)
    }

    #[test]
    fn normal_and_reversed_projection_have_exact_hit_boxes() {
        let frame = Fixture::default().frame();
        let normal = frame.presentation(false);
        assert_eq!(normal.candidates, [0, 0]);
        assert_eq!(
            normal.hits[0],
            Rect {
                left: 8,
                top: 18,
                right: 62,
                bottom: 30
            }
        );
        let reverse = frame.presentation(true);
        assert_eq!(reverse.preedit, 27);
        assert_eq!(reverse.candidates, [-1, -27]);
        assert_eq!(
            reverse.hits[0],
            Rect {
                left: 8,
                top: 17,
                right: 62,
                bottom: 29
            }
        );
        assert_eq!(
            reverse.hits[1],
            Rect {
                left: 8,
                top: 4,
                right: 62,
                bottom: 16
            }
        );
        assert_eq!(reverse.previous_page.top, 32);
        assert!(point(8, 17).inside(reverse.hits[0]));
        assert!(!point(62, 17).inside(reverse.hits[0]));
        assert!(!point(8, 29).inside(reverse.hits[0]));
    }

    #[test]
    fn hidden_panel_policy_preserves_tips_and_schema_menu() {
        let mut fixture = Fixture::default();
        fixture.style.values.margin_x = -1;
        assert!(fixture.frame().hidden());
        fixture.scale = 0.5;
        assert!(!fixture.frame().hidden()); // truncation before sign check
        fixture.scale = 1.0;
        fixture.status.schema_id = ".default".encode_utf16().collect();
        assert!(!fixture.frame().hidden());
        fixture.content.candidates.clear();
        fixture.content.preedit = FrameText::default();
        fixture.content.auxiliary.text = "tip".encode_utf16().collect();
        fixture.style.values.inline_preedit = true;
        assert!(fixture.frame().hidden());
        fixture.in_server = true;
        assert!(!fixture.frame().hidden());
    }

    #[test]
    fn press_requires_a_presented_frame_and_valid_revision() {
        let frame = Fixture::default().frame();
        let mut state = InteractionState::default();
        state.publish(&frame);
        assert!(!state.can_interact(false));
        assert_eq!(state.press(7, first(), false).action, CandidateAction::None);
        assert!(!state.has_press());
        state.presented(&frame, false);
        assert!(state.can_interact(false));
        assert!(!state.can_interact(true));
        assert_eq!(state.press(6, first(), false).action, CandidateAction::None);
        assert!(!state.has_press());
        state.press(7, first(), false);
        assert!(state.has_press());
        assert_eq!(
            state.release(first(), false).action,
            CandidateAction::Select
        );
        assert!(!state.has_press());
        assert_eq!(state.release(first(), false).action, CandidateAction::None);
    }

    #[test]
    fn unhighlighted_click_commits_without_waiting_for_highlight() {
        let frame = Fixture::default().frame();
        let mut state = InteractionState::default();
        state.publish(&frame);
        state.presented(&frame, false);
        let down = state.press(7, second(), false);
        assert!(state.has_press());
        assert_eq!(state.hover_index(), -1);
        assert_eq!(state.pressed_index(), 1);
        assert_eq!(state.bar_scale(), 0.8);
        // No response from the engine between the mouse messages.
        assert_eq!(
            state.release(second(), false),
            CandidateEvent {
                revision: 7,
                action: CandidateAction::Select,
                index: 1,
            }
        );
        assert_eq!(down.action, CandidateAction::Highlight);
        assert_eq!(down.index, 1);
        assert_eq!(state.hover_index(), -1);
        assert_eq!(state.bar_scale(), 1.0);
        assert_eq!(state.release(second(), false).action, CandidateAction::None);
    }

    #[test]
    fn timer_restores_marker_but_not_click_and_drag_out_only_cancels_commit() {
        let frame = Fixture::default().frame();
        let mut state = InteractionState::default();
        state.publish(&frame);
        state.presented(&frame, false);
        let down = state.press(7, second(), false);
        assert_eq!(down.action, CandidateAction::Highlight);
        assert_eq!(state.feedback().highlighted_override, 1);
        assert_eq!(state.feedback().bar_scale, 0.8);
        state.end_press_animation();
        assert!(state.has_press());
        assert_eq!(state.feedback().bar_scale, 1.0);
        assert_eq!(state.feedback().highlighted_override, 1);
        assert_eq!(
            state.release(second(), false).action,
            CandidateAction::Select
        );
        assert_eq!(state.feedback(), CandidateFeedback::default());
        assert_eq!(
            state.press(7, second(), false).action,
            CandidateAction::Highlight
        );
        assert_eq!(
            state.release(point(0, 0), false).action,
            CandidateAction::None
        );
        assert_eq!(state.feedback(), CandidateFeedback::default());
    }

    #[test]
    fn matching_highlight_ack_can_change_preedit_without_losing_press() {
        let mut fixture = Fixture::default();
        let old = fixture.frame();
        let mut state = InteractionState::default();
        state.publish(&old);
        state.presented(&old, false);
        assert_eq!(
            state.press(7, second(), false).action,
            CandidateAction::Highlight
        );
        fixture.revision = 8;
        fixture.content.highlighted = 1;
        fixture.content.preedit.text = "a bc".encode_utf16().collect();
        let ack = fixture.frame();
        assert!(!state.publish(&ack));
        assert_eq!(state.feedback().highlighted_override, 1);
        assert_eq!(state.feedback().bar_scale, 0.8);
        // The inline preedit changes, but the same visible hit still authorizes release.
        assert_eq!(
            state.release(second(), false),
            CandidateEvent {
                action: CandidateAction::Select,
                index: 1,
                revision: 8
            }
        );
        assert_eq!(state.feedback(), CandidateFeedback::default());

        state.publish(&old);
        state.presented(&old, false);
        state.press(7, second(), false);
        state.publish(&ack);
        state.presented(&ack, false);
        assert_eq!(state.feedback().bar_scale, 0.8);
        fixture.revision = 9;
        fixture.content.preedit.text = "different input".encode_utf16().collect();
        assert!(state.publish(&fixture.frame()));
        assert_eq!(state.release(second(), false).action, CandidateAction::None);
    }

    #[test]
    fn drag_out_and_context_gap_cancel_an_unhighlighted_click() {
        let frame = Fixture::default().frame();
        let mut state = InteractionState::default();
        state.publish(&frame);
        state.presented(&frame, false);
        state.press(7, second(), false);
        assert_eq!(state.release(first(), false).action, CandidateAction::None);
        state.press(7, second(), false);
        assert_eq!(
            state.release(point(0, 0), false).action,
            CandidateAction::None
        );
        state.press(7, second(), false);
        state.clear_current();
        state.publish(&frame);
        state.presented(&frame, false);
        assert_eq!(state.release(second(), false).action, CandidateAction::None);
        state.press(7, second(), false);
        state.reset();
        assert_eq!(state.release(second(), false).action, CandidateAction::None);
    }

    #[test]
    fn engine_hover_is_suppressed_during_click_but_not_after_release() {
        let mut fixture = Fixture::default();
        fixture.style.values.hover_type = 2;
        let frame = fixture.frame();
        let mut state = InteractionState::default();
        state.publish(&frame);
        state.presented(&frame, false);
        assert_eq!(
            state.hover(second(), false).event.action,
            CandidateAction::Highlight
        );
        state.press(7, second(), false);
        assert_eq!(
            state.hover(second(), false).event.action,
            CandidateAction::None
        );
        assert_eq!(state.release(second(), false).index, 1);
        assert_eq!(
            state.hover(second(), false).event.action,
            CandidateAction::Highlight
        );
    }

    #[test]
    fn highlight_revision_stays_clickable_before_repaint() {
        let mut fixture = Fixture::default();
        let old = fixture.frame();
        let mut state = InteractionState::default();
        state.publish(&old);
        state.presented(&old, false);
        assert_eq!(
            state.press(7, second(), false).action,
            CandidateAction::Highlight
        );
        assert!(state.has_press());
        fixture.revision = 8;
        fixture.content.highlighted = 1;
        let highlighted = fixture.frame();
        assert!(!state.publish(&highlighted));
        assert!(state.can_interact(false));
        assert_eq!(
            state.release(second(), false),
            CandidateEvent {
                revision: 8,
                action: CandidateAction::Select,
                index: 1
            }
        );
    }

    #[test]
    fn click_is_cancelled_if_presentation_is_lost_or_geometry_changes() {
        let mut fixture = Fixture::default();
        let old = fixture.frame();
        let mut state = InteractionState::default();
        state.publish(&old);
        state.presented(&old, false);
        state.press(7, first(), false);
        state.unpresented();
        assert_eq!(state.release(first(), false).action, CandidateAction::None);
        state.presented(&old, false);
        state.press(7, first(), false);
        fixture.revision += 1;
        fixture.layout.candidates[0].bounds.right += 1;
        let changed = fixture.frame();
        assert!(!state.publish(&changed));
        assert!(!state.can_interact(false));
        assert_eq!(state.release(first(), false).action, CandidateAction::None);
        state.presented(&changed, false);
        state.press(8, first(), false);
        assert_eq!(
            state.release(first(), false).action,
            CandidateAction::Select
        );
    }

    #[test]
    fn replacing_page_cancels_press_and_blocks_unpainted_geometry() {
        let mut fixture = Fixture::default();
        let old = fixture.frame();
        let mut state = InteractionState::default();
        state.publish(&old);
        state.presented(&old, false);
        state.press(7, first(), false);
        fixture.revision = 8;
        fixture.content.current_page = 1;
        let replacement = fixture.frame();
        assert!(state.publish(&replacement));
        assert!(!state.has_press());
        assert!(!state.can_interact(false));
        state.presented(&old, false); // nested native paint of an older frame
        assert!(!state.can_interact(false));
        state.presented(&replacement, false);
        assert!(state.can_interact(false));
        assert_eq!(state.release(first(), false).action, CandidateAction::None);
        assert!(!state.accepts(CandidateEvent {
            revision: 7,
            action: CandidateAction::Select,
            index: 0
        }));
    }

    #[test]
    fn different_style_or_geometry_waits_for_actual_presentation() {
        let mut fixture = Fixture::default();
        let old = fixture.frame();
        let mut state = InteractionState::default();
        state.publish(&old);
        state.presented(&old, false);
        fixture.revision += 1;
        fixture.style.values.candidate_back_color ^= 1;
        let changed = fixture.frame();
        state.publish(&changed);
        assert!(!state.can_interact(false));
        state.presented(&changed, false);
        assert!(state.can_interact(false));
        fixture.revision += 1;
        fixture.layout.candidates[0].bounds.right += 1;
        let changed_geometry = fixture.frame();
        state.publish(&changed_geometry);
        assert!(!state.can_interact(false));
        state.presented(&changed_geometry, true);
        assert!(!state.can_interact(false));
        assert!(state.can_interact(true));
    }

    #[test]
    fn page_buttons_have_priority_and_scroll_is_revision_tagged() {
        let mut fixture = Fixture::default();
        fixture.content.current_page = 1;
        fixture.layout.previous_page = fixture.layout.candidates[0].bounds;
        let frame = fixture.frame();
        let mut state = InteractionState::default();
        state.publish(&frame);
        state.presented(&frame, false);
        assert_eq!(
            state.press(7, first(), false).action,
            CandidateAction::PreviousPage
        );
        assert!(!state.has_press());
        assert_eq!(
            state.press(7, point(72, 10), false).action,
            CandidateAction::NextPage
        );
        assert_eq!(
            state.scroll(-120, false),
            CandidateEvent {
                revision: 7,
                action: CandidateAction::ScrollDown,
                index: 0
            }
        );
        assert_eq!(state.scroll(120, false).action, CandidateAction::ScrollUp);
        assert_eq!(state.scroll(0, false).action, CandidateAction::None);
        fixture.content.last_page = true;
        fixture.revision += 1;
        let last = fixture.frame();
        state.publish(&last);
        state.presented(&last, false);
        assert_eq!(
            state.press(8, point(72, 10), false).action,
            CandidateAction::None
        );
    }

    #[test]
    fn hover_mode_and_pointer_overlap_preserve_selection_rules() {
        let mut fixture = Fixture::default();
        let frame = fixture.frame();
        let mut state = InteractionState::default();
        state.publish(&frame);
        state.presented(&frame, false);
        assert!(state.hover(second(), false).redraw);
        assert_eq!(state.hover_index(), 1);
        assert!(!state.hover(second(), false).redraw);
        assert!(state.hover(first(), false).redraw);
        assert_eq!(state.hover_index(), -1);
        fixture.style.values.hover_type = 2;
        fixture.revision += 1;
        fixture.layout.candidates[0].bounds = fixture.layout.candidates[1].bounds;
        let overlapped = fixture.frame();
        state.publish(&overlapped);
        state.presented(&overlapped, false);
        let decision = state.hover(second(), false);
        assert_eq!(decision.event.action, CandidateAction::Highlight);
        assert_eq!(decision.event.index, 1);
        // Mouse-down chooses first matching candidate, not first non-highlighted.
        state.press(8, second(), false);
        assert_eq!(
            state.release(second(), false),
            CandidateEvent {
                revision: 8,
                action: CandidateAction::Select,
                index: 0,
            }
        );
    }

    #[test]
    fn exact_utf16_attributes_are_part_of_page_identity() {
        let mut fixture = Fixture::default();
        fixture.content.candidates[0].text = vec![0xd800, 0x41];
        fixture.content.preedit.attributes.push(FrameAttribute {
            range: FrameRange {
                start: 0,
                end: 1,
                cursor: -1,
            },
            kind: 1,
        });
        let frame = fixture.frame();
        assert_eq!(frame.content().candidates[0].text, [0xd800, 0x41]);
        fixture.content.preedit.attributes[0].range.end = 2;
        let changed = fixture.frame();
        assert!(!frame.same_candidate_page(&changed));
    }

    #[test]
    fn reset_and_cancel_clear_transient_state_without_replaying_events() {
        let frame = Fixture::default().frame();
        let mut state = InteractionState::default();
        state.publish(&frame);
        state.presented(&frame, false);
        state.press(7, first(), false);
        state.cancel_press();
        assert_eq!(state.release(first(), false).action, CandidateAction::None);
        state.hover(second(), false);
        state.clear_current();
        assert!(!state.can_interact(false));
        state.reset();
        assert_eq!(state.hover_index(), -1);
        assert!(!state.has_press());
        assert_eq!(state.scroll(120, false).action, CandidateAction::None);
    }
}
