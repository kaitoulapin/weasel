//! Value-only CXX boundary for the candidate layout solver.
#[cxx::bridge(namespace = "weasel::layout_data")]
pub mod generated {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Extent {
        pub width: i32,
        pub height: i32,
    }
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Rect {
        pub left: i32,
        pub top: i32,
        pub right: i32,
        pub bottom: i32,
    }
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct LineMetrics {
        pub height: i32,
        pub baseline: i32,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Alignment {
        Top,
        Center,
        Bottom,
    }
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MeasuredCandidate {
        pub label: Extent,
        pub text: Extent,
        pub comment: Extent,
        pub comment_visible: bool,
        // The legacy fullscreen pass reuses the solver. Retain the invisible
        // comment rectangle for geometry parity until that pass is migrated.
        pub previous_comment: Rect,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct PlacementOptions {
        pub initial_extent: Extent,
        pub offset_x: i32,
        pub offset_y: i32,
        pub margin_x: i32,
        pub margin_y: i32,
        pub spacing: i32,
        pub candidate_spacing: i32,
        pub hilite_spacing: i32,
        pub max_width: i32,
        pub max_height: i32,
        pub mark_gap: i32,
        pub highlighted: usize,
        pub reserve_mark_space: bool,
        pub automatic_line_box: bool,
        pub alignment: Alignment,
        pub label_line: LineMetrics,
        pub candidate_line: LineMetrics,
        pub comment_line: LineMetrics,
        pub label_enabled: bool,
        pub text_enabled: bool,
        pub minimum_text_width: i32,
        pub minimum_comment_width: i32,
        pub right_to_left: bool,
        pub vertical_text_left_to_right: bool,
        pub vertical_text_wrap: bool,
        pub rtl_origin_present: bool,
        pub rtl_origin: i32,
    }
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct PlacedCandidate {
        pub bounds: Rect,
        pub label: Rect,
        pub text: Rect,
        pub comment: Rect,
        pub row: usize,
    }
    #[derive(Debug, Default, PartialEq, Eq)]
    pub struct Placement {
        pub extent: Extent,
        pub candidates: Vec<PlacedCandidate>,
    }

    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ChromeOptions {
        pub vertical_text: bool,
        pub wrapped: bool,
        pub fullscreen: bool,
        pub show_icon: bool,
        pub icon_size: i32,
        pub offset_x: i32,
        pub offset_y: i32,
        pub margin_x: i32,
        pub margin_y: i32,
        pub spacing: i32,
        pub hilite_spacing: i32,
        pub hilite_padding_x: i32,
        pub hilite_padding_y: i32,
        pub border: i32,
    }
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct BlockPlacement {
        pub extent: Extent,
        pub rect: Rect,
    }
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct PageButtons {
        pub previous: Rect,
        pub next: Rect,
    }
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TextSegments {
        pub before: Extent,
        pub highlighted: Extent,
        pub after: Extent,
    }
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SegmentRects {
        pub before: Rect,
        pub highlighted: Rect,
        pub after: Rect,
    }
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MarkGeometry {
        pub width: i32,
        pub height: i32,
        pub gap: i32,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum WritingLayout {
        VerticalList,
        HorizontalList,
        VerticalText,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct RoundingOptions {
        pub layout: WritingLayout,
        pub inline_preedit: bool,
        pub reverse_vertical_text: bool,
        pub vertical_text_left_to_right: bool,
        pub vertical_text_wrap: bool,
        pub text_overflow: bool,
        pub first_overflow: bool,
    }
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Corners {
        pub top_left: bool,
        pub bottom_left: bool,
        pub top_right: bool,
        pub bottom_right: bool,
        pub hemispherical: bool,
    }
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RoundingInput {
        pub row: usize,
        pub overflow: bool,
        pub corners: Corners,
    }
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FontSizes {
        pub label: i32,
        pub candidate: i32,
        pub comment: i32,
    }
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FontFit {
        pub points: FontSizes,
        pub step: i32,
        pub resize: bool,
    }
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct PanelInsets {
        pub margin_x: i32,
        pub margin_y: i32,
        pub offset_x: i32,
        pub offset_y: i32,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct FrameRange {
        pub start: i32,
        pub end: i32,
        pub cursor: i32,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct FrameAttribute {
        pub range: FrameRange,
        pub kind: i32,
    }
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct FrameText {
        pub text: Vec<u16>,
        pub attributes: Vec<FrameAttribute>,
    }
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct FrameContent {
        pub preedit: FrameText,
        pub auxiliary: FrameText,
        pub current_page: i32,
        pub total_pages: i32,
        pub highlighted: i32,
        pub last_page: bool,
        pub candidates: Vec<FrameText>,
        pub labels: Vec<FrameText>,
        pub comments: Vec<FrameText>,
    }
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct FrameStatus {
        pub schema_id: Vec<u16>,
        pub schema_name: Vec<u16>,
        pub ascii_mode: bool,
        pub composing: bool,
        pub disabled: bool,
        pub full_shape: bool,
        pub icon_type: i32,
    }
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FrameCandidateGeometry {
        pub bounds: Rect,
        pub label: Rect,
        pub text: Rect,
        pub comment: Rect,
        pub rounding: Corners,
    }
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FrameTextGeometry {
        pub bounds: Rect,
        pub before: Rect,
        pub highlighted: Rect,
        pub after: Rect,
    }
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct FrameLayout {
        pub size: Extent,
        pub content: Rect,
        pub highlight: Rect,
        pub status_icon: Rect,
        pub previous_page: Rect,
        pub next_page: Rect,
        pub preedit: FrameTextGeometry,
        pub auxiliary: FrameTextGeometry,
        pub preedit_range: FrameRange,
        pub text_rounding: Corners,
        pub candidates: Vec<FrameCandidateGeometry>,
        pub offset_x: i32,
        pub offset_y: i32,
        pub mark_width: i32,
        pub mark_height: i32,
        pub mark_gap: i32,
        pub inline_preedit: bool,
        pub show_status_icon: bool,
    }
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct FramePresentation {
        pub preedit: i32,
        pub auxiliary: i32,
        pub candidates: Vec<i32>,
        pub hits: Vec<Rect>,
        pub previous_page: Rect,
        pub next_page: Rect,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum CandidateAction {
        None,
        Select,
        Highlight,
        PreviousPage,
        NextPage,
        ScrollUp,
        ScrollDown,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct CandidateEvent {
        pub revision: u64,
        pub action: CandidateAction,
        pub index: usize,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct HoverDecision {
        pub event: CandidateEvent,
        pub redraw: bool,
    }
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct PointerPoint {
        pub x: i32,
        pub y: i32,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum DrawKind {
        Shadow,
        Fill,
        Stroke,
        Text,
        Icon,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum TextRole {
        Preedit,
        Candidate,
        Label,
        Comment,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum TextDirection {
        Horizontal,
        HorizontalOverhang,
        VerticalLtr,
        VerticalRtl,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum IconRole {
        Chinese,
        Ascii,
        Full,
        Half,
        Disabled,
    }
    // Contiguous value-only draw list at the native graphics boundary.
    #[derive(Clone, Debug, PartialEq)]
    pub struct DrawCommand {
        pub kind: DrawKind,
        pub rect: Rect,
        pub color: u32,
        pub radius: f32,
        pub stroke_width: i32,
        pub corners: Corners,
        pub text_role: TextRole,
        pub text: Vec<u16>,
        pub icon: IconRole,
    }
    #[derive(Clone, Debug, PartialEq)]
    pub struct RenderScene {
        pub direction: TextDirection,
        pub commands: Vec<DrawCommand>,
    }

    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct PanelPositionInput {
        pub caret: Rect,
        pub work_area: Rect,
        pub window: Extent,
        pub dpi_scale: f32,
        pub adjust: bool,
        pub sticky: bool,
        pub reversed: bool,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct PanelPosition {
        pub origin: PointerPoint,
        pub sticky: bool,
        pub reversed: bool,
    }

    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct PathPoint {
        pub x: f32,
        pub y: f32,
    }
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct PathSegment {
        pub end: PathPoint,
        pub control_a: PathPoint,
        pub control_b: PathPoint,
        pub cubic: bool,
    }
    #[derive(Clone, Debug, PartialEq)]
    pub struct RoundedPath {
        pub start: PathPoint,
        pub segments: Vec<PathSegment>,
    }

    // Reuse the existing Rust style snapshot; do not define another style schema.
    unsafe extern "C++" {
        include!("weasel_style_bridge.h");
        #[namespace = "weasel::style_data"]
        type Style = crate::ffi::style_bridge::generated::Style;
    }

    extern "Rust" {
        type CandidateFrame;
        fn decode_candidate_archive(input: &[u16]) -> Result<FrameContent>;
        type InteractionState;
        fn make_candidate_frame(
            content: FrameContent,
            status: FrameStatus,
            style: Style,
            layout: FrameLayout,
            revision: u64,
            scale: f32,
            in_server: bool,
        ) -> Box<CandidateFrame>;
        fn make_candidate_frame_reusing_style(
            content: FrameContent,
            status: FrameStatus,
            previous: &CandidateFrame,
            layout: FrameLayout,
            revision: u64,
            scale: f32,
            in_server: bool,
        ) -> Box<CandidateFrame>;
        fn content(self: &CandidateFrame) -> &FrameContent;
        fn status(self: &CandidateFrame) -> &FrameStatus;
        fn style(self: &CandidateFrame) -> &Style;
        fn layout(self: &CandidateFrame) -> &FrameLayout;
        fn revision(self: &CandidateFrame) -> u64;
        fn hidden(self: &CandidateFrame) -> bool;
        fn dpi_scale(self: &CandidateFrame) -> f32;
        fn presentation(self: &CandidateFrame, reversed: bool) -> &FramePresentation;
        fn same_candidate_page(self: &CandidateFrame, other: &CandidateFrame) -> bool;
        fn same_hit_geometry(self: &CandidateFrame, other: &CandidateFrame) -> bool;
        fn accepts_event(self: &CandidateFrame, event: CandidateEvent) -> bool;

        fn format_candidate_label(label: &[u16], format: &[u16]) -> Vec<u16>;

        fn build_render_scene(
            frame: &CandidateFrame,
            reversed: bool,
            hover_index: i32,
            bar_scale: f32,
        ) -> RenderScene;

        fn build_render_scene_with_highlight(
            frame: &CandidateFrame,
            reversed: bool,
            hover_index: i32,
            bar_scale: f32,
            highlighted_override: i32,
        ) -> RenderScene;

        fn position_panel(frame: &CandidateFrame, input: &PanelPositionInput) -> PanelPosition;

        fn rounded_path(rect: Rect, radius: f32, corners: Corners) -> RoundedPath;

        fn new_interaction() -> Box<InteractionState>;
        fn publish(self: &mut InteractionState, frame: &CandidateFrame) -> bool;
        fn clear_current(self: &mut InteractionState);
        fn unpresented(self: &mut InteractionState);
        fn presented(self: &mut InteractionState, frame: &CandidateFrame, reversed: bool);
        fn can_interact(self: &InteractionState, reversed: bool) -> bool;
        fn cancel_press(self: &mut InteractionState);
        fn reset(self: &mut InteractionState);
        fn reset_hover(self: &mut InteractionState);
        fn hover_index(self: &InteractionState) -> i32;
        fn pressed_index(self: &InteractionState) -> i32;
        fn bar_scale(self: &InteractionState) -> f32;
        fn end_press_animation(self: &mut InteractionState);
        fn has_press(self: &InteractionState) -> bool;
        fn accepts(self: &InteractionState, event: CandidateEvent) -> bool;
        fn press(
            self: &mut InteractionState,
            revision: u64,
            point: PointerPoint,
            reversed: bool,
        ) -> CandidateEvent;
        fn release(
            self: &mut InteractionState,
            point: PointerPoint,
            reversed: bool,
        ) -> CandidateEvent;
        fn hover(self: &mut InteractionState, point: PointerPoint, reversed: bool)
        -> HoverDecision;
        fn scroll(self: &InteractionState, delta: i32, reversed: bool) -> CandidateEvent;

        fn corner_policy(
            options: &RoundingOptions,
            text: Corners,
            candidates: &mut [RoundingInput],
        ) -> Corners;
        fn fit_fonts(available: Extent, used: Extent, points: FontSizes, step: i32) -> FontFit;
        fn panel_insets(
            margin: Extent,
            padding: Extent,
            shadow_offset: Extent,
            shadow_radius: i32,
            border: i32,
        ) -> PanelInsets;

        fn inline_block(
            options: &ChromeOptions,
            extent: Extent,
            size: Extent,
            page: Extent,
            base_coord: i32,
            preedit: bool,
        ) -> BlockPlacement;
        fn status_icon(
            options: &ChromeOptions,
            extent: Extent,
            preedit: Rect,
            auxiliary: Rect,
            previous_icon: Rect,
        ) -> BlockPlacement;
        fn page_extent(options: &ChromeOptions, previous: Extent, next: Extent) -> Extent;
        fn page_buttons(
            options: &ChromeOptions,
            size: Extent,
            preedit: Rect,
            page: Extent,
            previous: Extent,
            next: Extent,
        ) -> PageButtons;
        fn text_extent(segments: TextSegments, vertical: bool, spacing: i32) -> Extent;
        fn text_segment_rects(
            base: Rect,
            segments: TextSegments,
            vertical: bool,
            spacing: i32,
        ) -> SegmentRects;
        fn mark_geometry(
            size: Extent,
            custom: bool,
            vertical: bool,
            explicit_spacing: bool,
            line_spacing: i32,
            hilite_spacing: i32,
        ) -> MarkGeometry;

        fn place_horizontal(
            options: &PlacementOptions,
            measured: &[MeasuredCandidate],
        ) -> Placement;
        fn place_vertical(options: &PlacementOptions, measured: &[MeasuredCandidate]) -> Placement;
        fn place_vertical_text(
            options: &PlacementOptions,
            measured: &[MeasuredCandidate],
        ) -> Placement;
        fn finish_vertical_text(placement: &mut Placement, height: i32, margin_y: i32);
        fn finish_horizontal(placement: &mut Placement, width: i32, margin_x: i32);
        fn finish_vertical(placement: &mut Placement, width: i32, options: &PlacementOptions);
    }
}

use crate::candidate::layout::{
    finish_horizontal, finish_vertical, finish_vertical_text, place_horizontal, place_vertical,
    place_vertical_text,
};

use crate::candidate::chrome::{
    inline_block, mark_geometry, page_buttons, page_extent, status_icon, text_extent,
    text_segment_rects,
};

use crate::candidate::chrome::{corner_policy, fit_fonts, panel_insets};

use crate::candidate::frame::{
    CandidateFrame, InteractionState, make_candidate_frame, make_candidate_frame_reusing_style,
    new_interaction,
};

use crate::candidate::scene::{build_render_scene, build_render_scene_with_highlight};

use crate::candidate::position::position_panel;

use crate::candidate::path::rounded_path;

use crate::candidate::label::format_candidate_label;

// SAFETY: the generated layout bridge owns the exact opaque Rust type with
// this qualified C++ name. Other CXX bridges only borrow it by reference.
unsafe impl cxx::ExternType for crate::candidate::frame::CandidateFrame {
    type Id = cxx::type_id!("weasel::layout_data::CandidateFrame");
    type Kind = cxx::kind::Opaque;
}

fn decode_candidate_archive(
    input: &[u16],
) -> Result<generated::FrameContent, crate::archive::ArchiveError> {
    crate::archive::decode_candidates(input)
}
