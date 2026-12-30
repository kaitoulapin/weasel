//! Synchronous adapter for the existing native measurements. The render crate
//! depends only on its safe trait and on Core's owned value models.
use crate::graphics::tip::fixture::fixture_hash;
use weasel_core::{
    Style,
    candidate::chrome::FontSizes,
    candidate::frame::{FrameContent, FrameLayout, FrameStatus, PointerPoint},
    candidate::layout::{Extent, LineMetrics, Rect},
};
use weasel_render::{LayoutMetrics, MeasureRole, capture_region};

#[cxx::bridge(namespace = "weasel::render")]
mod bridge {
    #[derive(Clone, Copy)]
    enum MoveDecision {
        Ignore,
        RepositionAndRedraw,
        Reposition,
    }
    struct MoveRequest {
        caret: Rect,
        content_empty: bool,
        follow_cursor: bool,
        show_status_icon: bool,
        cursor: PointerPoint,
        cursor_valid: bool,
        icon_size: i32,
    }
    unsafe extern "C++" {
        include!("weasel_layout_bridge.h");
        include!("weasel_style_bridge.h");
        include!("render_metrics_adapter.h");
        #[namespace = "weasel::layout_data"]
        type Extent = weasel_core::candidate::layout::Extent;
        #[namespace = "weasel::layout_data"]
        type Rect = weasel_core::candidate::layout::Rect;
        #[namespace = "weasel::layout_data"]
        type LineMetrics = weasel_core::candidate::layout::LineMetrics;
        #[namespace = "weasel::layout_data"]
        type FontSizes = weasel_core::candidate::chrome::FontSizes;
        #[namespace = "weasel::layout_data"]
        type FrameContent = weasel_core::candidate::frame::FrameContent;
        #[namespace = "weasel::layout_data"]
        type FrameStatus = weasel_core::candidate::frame::FrameStatus;
        #[namespace = "weasel::layout_data"]
        type PointerPoint = weasel_core::candidate::frame::PointerPoint;
        #[namespace = "weasel::layout_data"]
        type FrameLayout = weasel_core::candidate::frame::FrameLayout;
        #[namespace = "weasel::style_data"]
        type Style = weasel_core::Style;
        #[namespace = "weasel::layout_data"]
        type CandidateFrame = weasel_core::candidate::frame::CandidateFrame;
        type MetricsAdapter;
        fn dpi_scale(self: &MetricsAdapter) -> f32;
        fn status_icon_size(self: &MetricsAdapter) -> i32;
        fn measure(self: &MetricsAdapter, text: &[u16], role: u8) -> Extent;
        fn minimum_column_width(self: &MetricsAdapter, role: u8) -> i32;
        fn line_metrics(self: &MetricsAdapter, role: u8) -> LineMetrics;
        fn current_font_points(self: &MetricsAdapter) -> FontSizes;
        fn resize_fonts(self: &MetricsAdapter, points: FontSizes);
        fn highlight_overflow(
            self: &MetricsAdapter,
            background: Rect,
            highlight: Rect,
            background_radius: i32,
            highlight_radius: i32,
        ) -> bool;
    }
    extern "Rust" {
        fn fixture_hash(
            hwnd: isize,
            work: Rect,
            frame: &CandidateFrame,
            reversed: bool,
            hover: i32,
            bar: f32,
        ) -> u64;
        type PanelState;
        fn new_panel_state() -> Box<PanelState>;
        fn input_rect(self: &PanelState) -> Rect;
        fn anchor_rect(self: &PanelState) -> Rect;
        fn input_valid(self: &PanelState) -> bool;
        fn request_show(self: &mut PanelState);
        fn cancel_show(self: &mut PanelState);
        fn show_requested(self: &PanelState) -> bool;
        fn first_presented(self: &PanelState) -> bool;
        fn reveal_after_present(self: &mut PanelState) -> bool;
        fn sticky(self: &PanelState) -> bool;
        fn reversed(self: &PanelState) -> bool;
        fn generation(self: &PanelState) -> u64;
        fn next_revision(self: &mut PanelState) -> u64;
        fn reset_sticky(self: &mut PanelState);
        fn set_cursor(self: &mut PanelState, point: PointerPoint);
        fn cursor_changed(self: &mut PanelState, point: PointerPoint) -> bool;
        fn reset_window(self: &mut PanelState);
        fn resize_needed(self: &PanelState, size: Extent, client: Rect, ready: bool) -> bool;
        fn record_size(self: &mut PanelState, size: Extent);
        fn positioned(self: &mut PanelState, sticky: bool, reversed: bool, y: i32);
        fn move_input(state: &mut PanelState, input: MoveRequest) -> MoveDecision;
        fn move_external(state: &mut PanelState, input: MoveRequest) -> MoveDecision;
        fn mark_external_anchor_submitted(self: &mut PanelState, submitted: bool);
        fn capture_region(
            style: &Style,
            layout: &FrameLayout,
            hit: Rect,
            point: PointerPoint,
            client: Rect,
            scale: f32,
        ) -> Rect;
        fn build_layout(
            content: &FrameContent,
            status: &FrameStatus,
            style: &Style,
            work_area: Rect,
            metrics: &MetricsAdapter,
        ) -> FrameLayout;
    }
}
struct NativeMetrics<'a>(&'a bridge::MetricsAdapter);
fn role_id(role: MeasureRole) -> u8 {
    match role {
        MeasureRole::Preedit => 0,
        MeasureRole::Label => 1,
        MeasureRole::Candidate => 2,
        MeasureRole::Comment => 3,
        MeasureRole::Mark => 4,
    }
}
impl LayoutMetrics for NativeMetrics<'_> {
    fn dpi_scale(&self) -> f32 {
        self.0.dpi_scale()
    }
    fn status_icon_size(&self) -> i32 {
        self.0.status_icon_size()
    }
    fn measure(&mut self, text: &[u16], role: MeasureRole) -> Extent {
        self.0.measure(text, role_id(role))
    }
    fn minimum_column_width(&mut self, role: MeasureRole) -> i32 {
        self.0.minimum_column_width(role_id(role))
    }
    fn line_metrics(&self, role: MeasureRole) -> LineMetrics {
        self.0.line_metrics(role_id(role))
    }
    fn current_font_points(&self) -> FontSizes {
        self.0.current_font_points()
    }
    fn resize_fonts(&mut self, _style: &Style, points: FontSizes) {
        self.0.resize_fonts(points);
    }
    fn highlight_overflow(
        &mut self,
        background: Rect,
        highlight: Rect,
        background_radius: i32,
        highlight_radius: i32,
    ) -> bool {
        self.0
            .highlight_overflow(background, highlight, background_radius, highlight_radius)
    }
}
fn build_layout(
    content: &FrameContent,
    status: &FrameStatus,
    style: &Style,
    work_area: Rect,
    metrics: &bridge::MetricsAdapter,
) -> FrameLayout {
    weasel_render::build_layout(
        content,
        status,
        style,
        work_area,
        &mut NativeMetrics(metrics),
    )
    .unwrap_or_default()
}

fn new_panel_state() -> Box<PanelState> {
    Box::default()
}
fn move_input(state: &mut PanelState, input: bridge::MoveRequest) -> bridge::MoveDecision {
    move_with_mode(state, input, false)
}
fn move_external(state: &mut PanelState, input: bridge::MoveRequest) -> bridge::MoveDecision {
    move_with_mode(state, input, true)
}
fn move_with_mode(
    state: &mut PanelState,
    input: bridge::MoveRequest,
    external: bool,
) -> bridge::MoveDecision {
    let request = weasel_render::MoveInput {
        caret: input.caret,
        content_empty: input.content_empty,
        follow_cursor: input.follow_cursor,
        show_status_icon: input.show_status_icon,
        cursor: input.cursor_valid.then_some(input.cursor),
        icon_size: input.icon_size,
    };
    let decision = if external {
        state.0.move_external(request)
    } else {
        state.0.move_to(request)
    };
    match decision {
        weasel_render::MoveDecision::Ignore => bridge::MoveDecision::Ignore,
        weasel_render::MoveDecision::RepositionAndRedraw => {
            bridge::MoveDecision::RepositionAndRedraw
        }
        weasel_render::MoveDecision::Reposition => bridge::MoveDecision::Reposition,
    }
}

// CXX owns a local wrapper; the platform-neutral state itself remains in the
// safe render crate, with no dependency on CXX or platform callbacks.
#[derive(Default)]
struct PanelState(weasel_render::PanelState);
impl PanelState {
    fn input_rect(&self) -> Rect {
        self.0.input_rect()
    }
    fn anchor_rect(&self) -> Rect {
        self.0.anchor_rect()
    }
    fn input_valid(&self) -> bool {
        self.0.input_valid()
    }
    fn request_show(&mut self) {
        self.0.request_show();
    }
    fn cancel_show(&mut self) {
        self.0.cancel_show();
    }
    fn show_requested(&self) -> bool {
        self.0.show_requested()
    }
    fn first_presented(&self) -> bool {
        self.0.first_presented()
    }
    fn mark_external_anchor_submitted(&mut self, submitted: bool) {
        self.0.mark_external_anchor_submitted(submitted);
    }
    fn reveal_after_present(&mut self) -> bool {
        self.0.reveal_after_present()
    }
    fn sticky(&self) -> bool {
        self.0.sticky()
    }
    fn reversed(&self) -> bool {
        self.0.reversed()
    }
    fn generation(&self) -> u64 {
        self.0.generation()
    }
    fn next_revision(&mut self) -> u64 {
        self.0.next_revision()
    }
    fn reset_sticky(&mut self) {
        self.0.reset_sticky();
    }
    fn set_cursor(&mut self, point: PointerPoint) {
        self.0.set_cursor(point);
    }
    fn cursor_changed(&mut self, point: PointerPoint) -> bool {
        self.0.cursor_changed(point)
    }
    fn reset_window(&mut self) {
        self.0.reset_window();
    }
    fn resize_needed(&self, size: Extent, client: Rect, ready: bool) -> bool {
        self.0.resize_needed(size, client, ready)
    }
    fn record_size(&mut self, size: Extent) {
        self.0.record_size(size);
    }
    fn positioned(&mut self, sticky: bool, reversed: bool, y: i32) {
        self.0.positioned(sticky, reversed, y);
    }
}
