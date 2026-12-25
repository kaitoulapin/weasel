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

    extern "Rust" {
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

use crate::candidate_layout::{
    finish_horizontal, finish_vertical, finish_vertical_text, place_horizontal, place_vertical,
    place_vertical_text,
};

use crate::candidate_chrome::{
    inline_block, mark_geometry, page_buttons, page_extent, status_icon, text_extent,
    text_segment_rects,
};

use crate::candidate_chrome::{corner_policy, fit_fonts, panel_insets};
