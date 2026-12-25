#![forbid(unsafe_code)]
use weasel_core::{
    Style,
    candidate::chrome::{self as chrome, *},
    candidate::frame::{
        FrameCandidateGeometry, FrameContent, FrameLayout, FrameRange, FrameStatus, FrameText,
        FrameTextGeometry,
    },
    candidate::label::format_candidate_label,
    candidate::layout::{self as placement, *},
};

const MAX_CANDIDATES: usize = 100;
const MAX_FULLSCREEN_PASSES: usize = 128;
const ALPHA: u32 = 0xff00_0000;
const INLINE_PREEDIT_CAPABLE: i32 = 1;
const HIGHLIGHTED: i32 = 1;
const PREVIOUS_PAGE: &[u16] = &[b'<' as u16];
const NEXT_PAGE: &[u16] = &[b'>' as u16];
const DEFAULT_MARK: &[u16] = &[b'|' as u16];
const ROUND: Corners = Corners {
    top_left: true,
    bottom_left: true,
    top_right: true,
    bottom_right: true,
    hemispherical: false,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeasureRole {
    Preedit,
    Label,
    Candidate,
    Comment,
    Mark,
}

/// All measurements are in physical pixels. A backend owns fonts, shaping,
/// and shape containment; no platform handles are part of the layout model.
pub trait LayoutMetrics {
    fn dpi_scale(&self) -> f32;
    fn status_icon_size(&self) -> i32;
    fn measure(&mut self, text: &[u16], role: MeasureRole) -> Extent;
    fn minimum_column_width(&mut self, role: MeasureRole) -> i32;
    fn line_metrics(&self, role: MeasureRole) -> LineMetrics;
    fn current_font_points(&self) -> FontSizes;
    fn resize_fonts(&mut self, style: &Style, points: FontSizes);
    fn highlight_overflow(
        &mut self,
        background: Rect,
        highlight: Rect,
        background_radius: i32,
        highlight_radius: i32,
    ) -> bool;
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LayoutKind {
    Vertical,
    Horizontal,
    VerticalText,
}
impl LayoutKind {
    fn from_style(style: &Style) -> Option<Self> {
        match style.values.layout_type {
            0 | 3 => Some(Self::Vertical),
            1 | 4 => Some(Self::Horizontal),
            2 | 5 => Some(Self::VerticalText),
            _ => None,
        }
    }
}
fn fullscreen(style: &Style) -> bool {
    matches!(style.values.layout_type, 3..=5)
}
fn uses_automatic_line_box(style: &Style, kind: LayoutKind) -> bool {
    (style.values.linespacing == 0 || style.values.baseline == 0)
        && kind != LayoutKind::VerticalText
}
fn translate(r: &mut Rect, x: i32, y: i32) {
    r.left += x;
    r.right += x;
    r.top += y;
    r.bottom += y;
}
fn inflate(mut r: Rect, x: i32, y: i32) -> Rect {
    r.left -= x;
    r.right += x;
    r.top -= y;
    r.bottom += y;
    r
}
fn empty(r: Rect) -> bool {
    r.left >= r.right || r.top >= r.bottom
}
fn visible(c: u32) -> bool {
    c & ALPHA != 0
}
fn rect_size(r: Rect) -> Extent {
    Extent {
        width: r.right - r.left,
        height: r.bottom - r.top,
    }
}
fn full_rect(size: Extent) -> Rect {
    Rect {
        left: 0,
        top: 0,
        right: size.width,
        bottom: size.height,
    }
}
fn last_range(text: &FrameText) -> FrameRange {
    text.attributes
        .iter()
        .rev()
        .find(|a| a.kind == HIGHLIGHTED)
        .map_or_else(FrameRange::default, |a| a.range)
}
fn split_text(text: &FrameText) -> Option<[&[u16]; 3]> {
    let r = last_range(text);
    let start = usize::try_from(r.start).ok()?.min(text.text.len());
    let end = usize::try_from(r.end).ok()?.min(text.text.len());
    if start >= end {
        return None;
    }
    Some([
        &text.text[..start],
        &text.text[start..end],
        &text.text[end..],
    ])
}
fn text_segments(
    metrics: &mut impl LayoutMetrics,
    parts: [&[u16]; 3],
    skip_empty: bool,
) -> TextSegments {
    let mut measure = |text: &[u16]| {
        if skip_empty && text.is_empty() {
            Extent::default()
        } else {
            metrics.measure(text, MeasureRole::Preedit)
        }
    };
    TextSegments {
        before: measure(parts[0]),
        highlighted: measure(parts[1]),
        after: measure(parts[2]),
    }
}
fn text_size(
    metrics: &mut impl LayoutMetrics,
    text: &FrameText,
    vertical: bool,
    spacing: i32,
) -> Extent {
    if text.text.is_empty() {
        Extent::default()
    } else if let Some(parts) = split_text(text) {
        chrome::text_extent(text_segments(metrics, parts, false), vertical, spacing)
    } else {
        metrics.measure(&text.text, MeasureRole::Preedit)
    }
}
fn segment_rects(
    metrics: &mut impl LayoutMetrics,
    base: Rect,
    text: &FrameText,
    vertical: bool,
    spacing: i32,
) -> FrameTextGeometry {
    if !empty(base)
        && let Some(parts) = split_text(text)
    {
        let rects = chrome::text_segment_rects(
            base,
            text_segments(metrics, parts, true),
            vertical,
            spacing,
        );
        return FrameTextGeometry {
            bounds: base,
            before: rects.before,
            highlighted: rects.highlighted,
            after: rects.after,
        };
    }
    FrameTextGeometry {
        bounds: base,
        ..Default::default()
    }
}
fn scaled_style(original: &Style, scale: f32) -> Style {
    let mut style = original.clone();
    let v = &mut style.values;
    for value in [
        &mut v.min_width,
        &mut v.min_height,
        &mut v.max_width,
        &mut v.max_height,
        &mut v.border,
        &mut v.margin_x,
        &mut v.margin_y,
        &mut v.spacing,
        &mut v.candidate_spacing,
        &mut v.hilite_spacing,
        &mut v.hilite_padding_x,
        &mut v.hilite_padding_y,
        &mut v.round_corner,
        &mut v.round_corner_ex,
        &mut v.shadow_radius,
        &mut v.shadow_offset_x,
        &mut v.shadow_offset_y,
    ] {
        *value = (*value as f32 * scale) as i32;
    }
    style
}
struct Measured {
    preedit: Extent,
    aux: Extent,
    previous: Extent,
    next: Extent,
    candidates: Vec<MeasuredCandidate>,
    label_line: LineMetrics,
    candidate_line: LineMetrics,
    comment_line: LineMetrics,
    mark: Extent,
}
struct Layout<'a> {
    content: &'a FrameContent,
    style: Style,
    kind: LayoutKind,
    insets: PanelInsets,
    icon_size: i32,
    highlighted: usize,
    page_enabled: bool,
    automatic: bool,
    frame: FrameLayout,
}
impl<'a> Layout<'a> {
    fn new(
        content: &'a FrameContent,
        status: &FrameStatus,
        original: &Style,
        metrics: &impl LayoutMetrics,
        kind: LayoutKind,
    ) -> Self {
        let style = scaled_style(original, metrics.dpi_scale());
        let v = &style.values;
        let insets = chrome::panel_insets(
            Extent {
                width: v.margin_x,
                height: v.margin_y,
            },
            Extent {
                width: v.hilite_padding_x,
                height: v.hilite_padding_y,
            },
            Extent {
                width: v.shadow_offset_x,
                height: v.shadow_offset_y,
            },
            v.shadow_radius,
            v.border,
        );
        let count = content.candidates.len().min(MAX_CANDIDATES);
        let highlighted = usize::try_from(content.highlighted)
            .ok()
            .filter(|i| *i < count)
            .unwrap_or(0);
        let inline_preedit = v.inline_preedit
            && style.client_caps & INLINE_PREEDIT_CAPABLE != 0
            && !matches!(v.layout_type, 3 | 4);
        let show_status_icon = ((status.ascii_mode && !v.inline_preedit)
            || !status.composing
            || !content.auxiliary.text.is_empty())
            && !(fullscreen(&style) && !content.auxiliary.text.is_empty());
        let frame = FrameLayout {
            offset_x: insets.offset_x,
            offset_y: insets.offset_y,
            mark_width: 4,
            mark_gap: 8,
            inline_preedit,
            show_status_icon,
            text_rounding: ROUND,
            candidates: vec![
                FrameCandidateGeometry {
                    rounding: ROUND,
                    ..Default::default()
                };
                count
            ],
            ..Default::default()
        };
        Self {
            content,
            kind,
            insets,
            icon_size: metrics.status_icon_size(),
            highlighted,
            page_enabled: visible(v.prevpage_color) && visible(v.nextpage_color),
            automatic: uses_automatic_line_box(&style, kind),
            style,
            frame,
        }
    }
    fn has_preedit(&self) -> bool {
        !self.frame.inline_preedit && !self.content.preedit.text.is_empty()
    }
    fn has_aux(&self) -> bool {
        !self.content.auxiliary.text.is_empty()
    }
    fn vertical(&self) -> bool {
        self.kind == LayoutKind::VerticalText
    }
    fn wrapped(&self) -> bool {
        self.vertical() && self.style.values.vertical_text_with_wrap
    }
    fn chrome(&self) -> ChromeOptions {
        let v = &self.style.values;
        ChromeOptions {
            vertical_text: self.vertical(),
            wrapped: self.wrapped(),
            fullscreen: fullscreen(&self.style),
            show_icon: self.frame.show_status_icon,
            icon_size: self.icon_size,
            offset_x: self.insets.offset_x,
            offset_y: self.insets.offset_y,
            margin_x: self.insets.margin_x,
            margin_y: self.insets.margin_y,
            spacing: v.spacing,
            hilite_spacing: v.hilite_spacing,
            hilite_padding_x: v.hilite_padding_x,
            hilite_padding_y: v.hilite_padding_y,
            border: v.border,
        }
    }
    fn measure(&mut self, metrics: &mut impl LayoutMetrics) -> Measured {
        let v = &self.style.values;
        let preedit = text_size(
            metrics,
            &self.content.preedit,
            self.vertical(),
            v.hilite_spacing,
        );
        self.frame.preedit_range = last_range(&self.content.preedit);
        let aux = text_size(
            metrics,
            &self.content.auxiliary,
            self.vertical(),
            v.hilite_spacing,
        );
        let previous = metrics.measure(PREVIOUS_PAGE, MeasureRole::Preedit);
        let next = metrics.measure(NEXT_PAGE, MeasureRole::Preedit);
        let line = |role, valid| {
            if self.automatic && valid {
                metrics.line_metrics(role)
            } else {
                LineMetrics::default()
            }
        };
        let label_line = line(MeasureRole::Label, v.label_font_point > 0);
        let candidate_line = line(MeasureRole::Candidate, v.font_point > 0);
        let comment_line = line(MeasureRole::Comment, v.comment_font_point > 0);
        let mut candidates = Vec::with_capacity(self.frame.candidates.len());
        for (index, item) in self
            .content
            .candidates
            .iter()
            .take(MAX_CANDIDATES)
            .enumerate()
        {
            let label = self.content.labels.get(index).map_or(&[][..], |x| &x.text);
            let comment = self
                .content
                .comments
                .get(index)
                .map_or(&[][..], |x| &x.text);
            let color = if index == self.highlighted {
                v.hilited_comment_text_color
            } else {
                v.comment_text_color
            };
            candidates.push(MeasuredCandidate {
                label: if v.label_font_point > 0 {
                    metrics.measure(
                        &format_candidate_label(label, &self.style.label_text_format),
                        MeasureRole::Label,
                    )
                } else {
                    Extent::default()
                },
                text: if v.font_point > 0 {
                    metrics.measure(&item.text, MeasureRole::Candidate)
                } else {
                    Extent::default()
                },
                comment: if v.comment_font_point > 0 {
                    metrics.measure(comment, MeasureRole::Comment)
                } else {
                    Extent::default()
                },
                comment_visible: !comment.is_empty() && v.comment_font_point > 0 && visible(color),
                previous_comment: self.frame.candidates[index].comment,
            });
        }
        let mark = if self.style.mark_text.is_empty() {
            Extent::default()
        } else {
            metrics.measure(&self.style.mark_text, MeasureRole::Mark)
        };
        Measured {
            preedit,
            aux,
            previous,
            next,
            candidates,
            label_line,
            candidate_line,
            comment_line,
            mark,
        }
    }
    fn mark_gap(&mut self, metrics: &mut impl LayoutMetrics, measured: &Measured) -> i32 {
        let v = &self.style.values;
        let enabled = visible(v.hilited_mark_color);
        if !enabled || measured.candidates.is_empty() {
            if self.wrapped() {
                return if enabled { self.frame.mark_gap } else { 0 };
            }
            self.frame.mark_width = 0;
            self.frame.mark_height = 0;
            self.frame.mark_gap = 0;
            return 0;
        }
        let custom = !self.style.mark_text.is_empty();
        let size = if !custom {
            metrics.measure(DEFAULT_MARK, MeasureRole::Mark)
        } else if self.wrapped() {
            metrics.measure(&self.style.mark_text, MeasureRole::Mark)
        } else {
            measured.mark
        };
        let mark = chrome::mark_geometry(
            size,
            custom,
            self.vertical(),
            v.linespacing != 0 && v.baseline != 0,
            v.linespacing,
            v.hilite_spacing,
        );
        self.frame.mark_width = mark.width;
        self.frame.mark_height = mark.height;
        self.frame.mark_gap = mark.gap;
        mark.gap
    }
    fn page_extent(&self, metrics: &mut impl LayoutMetrics, measured: &Measured) -> Extent {
        let (previous, next) = if self.wrapped() {
            (measured.previous, measured.next)
        } else if !self.frame.inline_preedit {
            (
                metrics.measure(PREVIOUS_PAGE, MeasureRole::Preedit),
                metrics.measure(NEXT_PAGE, MeasureRole::Preedit),
            )
        } else {
            (Extent::default(), Extent::default())
        };
        if self.page_enabled {
            chrome::page_extent(&self.chrome(), previous, next)
        } else {
            Extent::default()
        }
    }
    fn placement_options(
        &self,
        metrics: &mut impl LayoutMetrics,
        measured: &Measured,
        extent: Extent,
        gap: i32,
    ) -> PlacementOptions {
        let v = &self.style.values;
        let columns =
            self.kind == LayoutKind::Vertical && self.automatic && !measured.candidates.is_empty();
        let minimum_text_width = if columns && v.font_point > 0 {
            metrics.minimum_column_width(MeasureRole::Candidate)
        } else {
            0
        };
        let minimum_comment_width = if columns
            && v.comment_font_point > 0
            && (visible(v.comment_text_color) || visible(v.hilited_comment_text_color))
            && self.content.comments.iter().any(|x| !x.text.is_empty())
        {
            metrics.minimum_column_width(MeasureRole::Comment)
        } else {
            0
        };
        PlacementOptions {
            initial_extent: extent,
            offset_x: self.insets.offset_x,
            offset_y: self.insets.offset_y,
            margin_x: self.insets.margin_x,
            margin_y: self.insets.margin_y,
            spacing: v.spacing,
            candidate_spacing: v.candidate_spacing,
            hilite_spacing: v.hilite_spacing,
            max_width: v.max_width,
            max_height: v.max_height,
            mark_gap: gap,
            highlighted: self.highlighted,
            reserve_mark_space: v.reserve_mark_space,
            automatic_line_box: self.automatic,
            alignment: match v.align_type {
                0 => Alignment::Bottom,
                1 => Alignment::Center,
                _ => Alignment::Top,
            },
            label_line: measured.label_line,
            candidate_line: measured.candidate_line,
            comment_line: measured.comment_line,
            label_enabled: v.label_font_point > 0,
            text_enabled: v.font_point > 0,
            minimum_text_width,
            minimum_comment_width,
            right_to_left: v.vertical_right_to_left,
            vertical_text_left_to_right: v.vertical_text_left_to_right,
            vertical_text_wrap: v.vertical_text_with_wrap,
            rtl_origin_present: self.has_preedit() || self.has_aux(),
            rtl_origin: if self.has_preedit() {
                self.frame.preedit.bounds.left
            } else {
                self.frame.auxiliary.bounds.left
            },
        }
    }
    fn icon(&mut self, extent: Extent) -> Extent {
        let icon = chrome::status_icon(
            &self.chrome(),
            extent,
            self.frame.preedit.bounds,
            self.frame.auxiliary.bounds,
            self.frame.status_icon,
        );
        self.frame.status_icon = icon.rect;
        icon.extent
    }
    fn apply_placement(&mut self, placement: &Placement) {
        for (frame, p) in self.frame.candidates.iter_mut().zip(&placement.candidates) {
            frame.bounds = p.bounds;
            frame.label = p.label;
            frame.text = p.text;
            frame.comment = p.comment;
        }
        self.frame.highlight = self
            .frame
            .candidates
            .get(self.highlighted)
            .map_or(Rect::default(), |c| c.bounds);
    }
    fn relocate_header(&mut self, placement: &Placement) {
        if self.style.values.vertical_text_left_to_right {
            return;
        }
        if let Some(first) = placement.candidates.first() {
            let right = first.bounds.right + self.style.values.spacing;
            if self.has_preedit() {
                let r = &mut self.frame.preedit.bounds;
                translate(r, right - r.left, 0);
            }
            if self.has_aux() {
                let r = &mut self.frame.auxiliary.bounds;
                translate(r, right - r.left, 0);
            }
        }
    }
    fn rounding(&mut self, metrics: &mut impl LayoutMetrics, placement: &Placement) {
        let v = &self.style.values;
        let background = inflate(
            full_rect(self.frame.size),
            -self.insets.offset_x - 1,
            -self.insets.offset_y - 1,
        );
        let mut overflows = |r| {
            metrics.highlight_overflow(
                background,
                inflate(r, v.hilite_padding_x, v.hilite_padding_y),
                v.round_corner_ex,
                v.round_corner,
            )
        };
        let text_overflow = !v.inline_preedit && overflows(self.frame.preedit.bounds);
        let first_overflow = self
            .frame
            .candidates
            .first()
            .is_some_and(|c| overflows(c.bounds));
        let mut inputs: Vec<_> = self
            .frame
            .candidates
            .iter()
            .zip(&placement.candidates)
            .map(|(c, p)| RoundingInput {
                row: p.row,
                overflow: (text_overflow || first_overflow) && overflows(c.bounds),
                corners: c.rounding,
            })
            .collect();
        let options = RoundingOptions {
            layout: match self.kind {
                LayoutKind::Vertical => WritingLayout::VerticalList,
                LayoutKind::Horizontal => WritingLayout::HorizontalList,
                LayoutKind::VerticalText => WritingLayout::VerticalText,
            },
            inline_preedit: v.inline_preedit,
            reverse_vertical_text: v.vertical_text_left_to_right && v.layout_type == 2,
            vertical_text_left_to_right: v.vertical_text_left_to_right,
            vertical_text_wrap: self.wrapped(),
            text_overflow,
            first_overflow,
        };
        self.frame.text_rounding =
            chrome::corner_policy(&options, self.frame.text_rounding, &mut inputs);
        for (c, input) in self.frame.candidates.iter_mut().zip(inputs) {
            c.rounding = input.corners;
        }
    }
    fn do_layout(&mut self, metrics: &mut impl LayoutMetrics) {
        let measured = self.measure(metrics);
        let gap = self.mark_gap(metrics, &measured);
        let page = self.page_extent(metrics, &measured);
        let i = self.insets;
        let spacing = self.style.values.spacing;
        let kind = self.kind;
        let wrapped = self.wrapped();
        let (mut extent, base) = match kind {
            LayoutKind::Vertical => (
                Extent {
                    width: 0,
                    height: i.margin_y,
                },
                i.margin_x,
            ),
            LayoutKind::Horizontal => (
                Extent {
                    width: i.offset_x + i.margin_x,
                    height: i.offset_y + i.margin_y,
                },
                i.offset_x + i.margin_x,
            ),
            LayoutKind::VerticalText => (
                Extent {
                    width: i.offset_x + i.margin_x,
                    height: i.offset_y,
                },
                i.offset_y + i.margin_y,
            ),
        };
        let header = |extent, size, preedit| {
            chrome::inline_block(&self.chrome(), extent, size, page, base, preedit)
        };
        if self.has_preedit() {
            let p = header(extent, measured.preedit, true);
            extent = p.extent;
            self.frame.preedit.bounds = p.rect;
            if kind == LayoutKind::Vertical {
                translate(&mut self.frame.preedit.bounds, i.offset_x, i.offset_y);
            }
        }
        // Recreate the closure after updating the frame to avoid a borrowed
        // layout across mutable state changes.
        if self.has_aux() {
            let p = chrome::inline_block(&self.chrome(), extent, measured.aux, page, base, false);
            extent = p.extent;
            self.frame.auxiliary.bounds = p.rect;
            if kind == LayoutKind::Vertical {
                translate(&mut self.frame.auxiliary.bounds, i.offset_x, i.offset_y);
            }
        }
        let options = self.placement_options(metrics, &measured, extent, gap);
        let mut placed = match kind {
            LayoutKind::Vertical => placement::place_vertical(&options, &measured.candidates),
            LayoutKind::Horizontal => placement::place_horizontal(&options, &measured.candidates),
            LayoutKind::VerticalText => {
                placement::place_vertical_text(&options, &measured.candidates)
            }
        };
        let count = measured.candidates.len();
        let has_header = self.has_preedit() || self.has_aux();
        let min_width = self.style.values.min_width;
        let min_height = self.style.values.min_height;
        let minimum = |extent: &mut Extent| {
            if count != 0 {
                extent.width = extent.width.max(min_width);
                extent.height = extent.height.max(min_height);
            }
        };
        match kind {
            LayoutKind::Vertical => {
                extent = placed.extent;
                if count == 0 && has_header {
                    extent.height -= spacing;
                }
                extent.height += i.margin_y;
                minimum(&mut extent);
                extent = self.icon(extent);
                placement::finish_vertical(&mut placed, extent.width, &options);
                self.apply_placement(&placed);
                self.frame.size = Extent {
                    width: extent.width + 2 * i.offset_x,
                    height: extent.height + 2 * i.offset_y,
                };
            }
            LayoutKind::Horizontal => {
                if count != 0 {
                    extent = placed.extent;
                } else {
                    if has_header {
                        extent.height -= spacing;
                    }
                    extent.height -= i.offset_y;
                    extent.width += self.style.values.hilite_spacing + self.style.values.border;
                }
                extent.width += i.margin_x;
                extent.height += i.margin_y;
                minimum(&mut extent);
                placement::finish_horizontal(&mut placed, extent.width, i.margin_x);
                self.apply_placement(&placed);
                extent = self.icon(extent);
                self.frame.size = Extent {
                    width: extent.width + i.offset_x,
                    height: extent.height + 2 * i.offset_y,
                };
            }
            LayoutKind::VerticalText if wrapped => {
                if count != 0 {
                    extent = placed.extent;
                } else {
                    extent.width -= spacing + i.offset_x;
                }
                self.relocate_header(&placed);
                self.apply_placement(&placed);
                extent.width += i.margin_x;
                extent.height += i.margin_y;
                minimum(&mut extent);
                extent = self.icon(extent);
                self.frame.size = Extent {
                    width: extent.width + 2 * i.offset_x,
                    height: extent.height + i.offset_y,
                };
            }
            LayoutKind::VerticalText => {
                extent = placed.extent;
                if count == 0 {
                    extent.width -= spacing;
                }
                self.relocate_header(&placed);
                extent.height += i.margin_y;
                minimum(&mut extent);
                extent = self.icon(extent);
                placement::finish_vertical_text(&mut placed, extent.height, i.margin_y);
                self.apply_placement(&placed);
                self.frame.size = Extent {
                    width: extent.width + i.offset_x,
                    height: extent.height + i.offset_y,
                };
            }
        }
        if self.page_enabled && count > 0 && !self.style.values.inline_preedit {
            let buttons = chrome::page_buttons(
                &self.chrome(),
                self.frame.size,
                self.frame.preedit.bounds,
                page,
                measured.previous,
                measured.next,
            );
            self.frame.previous_page = buttons.previous;
            self.frame.next_page = buttons.next;
        }
        // The old vertical/unwrapped paths measured sub-segments before shape
        // containment, while horizontal/wrapped paths did the reverse.
        let round_first = kind == LayoutKind::Horizontal || wrapped;
        if round_first {
            self.rounding(metrics, &placed);
        }
        self.frame.preedit = segment_rects(
            metrics,
            self.frame.preedit.bounds,
            &self.content.preedit,
            self.vertical(),
            self.style.values.hilite_spacing,
        );
        self.frame.auxiliary = segment_rects(
            metrics,
            self.frame.auxiliary.bounds,
            &self.content.auxiliary,
            self.vertical(),
            self.style.values.hilite_spacing,
        );
        if !round_first {
            self.rounding(metrics, &placed);
        }
        self.frame.content = inflate(full_rect(self.frame.size), -i.offset_x, -i.offset_y);
    }
}

/// Construct one layout using the backend's live measurements, including the
/// original fullscreen font-fit loop. Invalid style discriminants are rejected.
pub fn build_layout(
    content: &FrameContent,
    status: &FrameStatus,
    style: &Style,
    work_area: Rect,
    metrics: &mut impl LayoutMetrics,
) -> Option<FrameLayout> {
    let kind = LayoutKind::from_style(style)?;
    let mut layout = Layout::new(content, status, style, metrics, kind);
    if !fullscreen(style) {
        layout.do_layout(metrics);
        return Some(layout.frame);
    }
    let mut outer = Layout::new(content, status, style, metrics, kind);
    if content.candidates.is_empty()
        && content.preedit.text.is_empty()
        && content.auxiliary.text.is_empty()
    {
        outer.icon(Extent::default());
        outer.frame.size = Extent {
            width: outer.frame.status_icon.right,
            height: outer.frame.status_icon.bottom,
        };
        return Some(outer.frame);
    }
    let size = rect_size(work_area);
    let available = Extent {
        width: size.width - 2 * outer.insets.offset_x,
        height: size.height - 2 * outer.insets.offset_y,
    };
    let mut step = 32;
    // Repeated font sizes must be remeasured, retaining the old invisible
    // rectangle and corner state until the final pass.
    for pass in 0..MAX_FULLSCREEN_PASSES {
        layout.do_layout(metrics);
        let points = metrics.current_font_points();
        let fit = chrome::fit_fonts(available, layout.frame.size, points, step);
        step = fit.step;
        if !fit.resize || fit.points == points || pass + 1 == MAX_FULLSCREEN_PASSES {
            break;
        }
        metrics.resize_fonts(&outer.style, fit.points);
    }
    let inner = layout.frame;
    let mut result = outer.frame;
    let x = (size.width - inner.size.width) / 2;
    let y = (size.height - inner.size.height) / 2;
    let offset = |mut r| {
        translate(&mut r, x, y);
        r
    };
    let text = |t: FrameTextGeometry| FrameTextGeometry {
        bounds: offset(t.bounds),
        before: offset(t.before),
        highlighted: offset(t.highlighted),
        after: offset(t.after),
    };
    result.size = size;
    result.content = inflate(
        full_rect(size),
        -outer.insets.offset_x,
        -outer.insets.offset_y,
    );
    result.mark_width = inner.mark_width;
    result.mark_height = inner.mark_height;
    result.mark_gap = inner.mark_gap;
    result.preedit = text(inner.preedit);
    result.auxiliary = text(inner.auxiliary);
    // Preserve the native fullscreen auxiliary-centering order. Only the
    // auxiliary bounds are re-centered; measured segments retain their offset.
    if style.values.layout_type == 5 && !content.auxiliary.text.is_empty() {
        let r = &mut result.auxiliary.bounds;
        let dx = size.width / 2 - (r.left + r.right) / 2;
        let dy = size.height / 2 - (r.top + r.bottom) / 2;
        translate(r, dx, dy);
    }
    result.highlight = offset(inner.highlight);
    result.previous_page = offset(inner.previous_page);
    result.next_page = offset(inner.next_page);
    result.preedit_range = inner.preedit_range;
    for (candidate, p) in result.candidates.iter_mut().zip(inner.candidates) {
        candidate.bounds = offset(p.bounds);
        candidate.label = offset(p.label);
        candidate.text = offset(p.text);
        candidate.comment = offset(p.comment);
    }
    result.status_icon = if inner.status_icon == Rect::default() {
        inner.status_icon
    } else {
        offset(inner.status_icon)
    };
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use weasel_core::candidate::frame::{FrameAttribute, FrameRange};
    #[derive(Default)]
    struct Measurements {
        resizes: usize,
    }
    impl LayoutMetrics for Measurements {
        fn dpi_scale(&self) -> f32 {
            1.0
        }
        fn status_icon_size(&self) -> i32 {
            16
        }
        fn measure(&mut self, text: &[u16], _role: MeasureRole) -> Extent {
            Extent {
                width: text.len() as i32 * 10,
                height: if text.is_empty() { 0 } else { 20 },
            }
        }
        fn minimum_column_width(&mut self, _role: MeasureRole) -> i32 {
            20
        }
        fn line_metrics(&self, _role: MeasureRole) -> LineMetrics {
            LineMetrics {
                height: 20,
                baseline: 16,
            }
        }
        fn current_font_points(&self) -> FontSizes {
            FontSizes {
                label: 1,
                candidate: 1,
                comment: 1,
            }
        }
        fn resize_fonts(&mut self, _style: &Style, _points: FontSizes) {
            self.resizes += 1;
        }
        fn highlight_overflow(
            &mut self,
            _background: Rect,
            _highlight: Rect,
            _background_radius: i32,
            _highlight_radius: i32,
        ) -> bool {
            false
        }
    }
    fn input() -> (FrameContent, FrameStatus, Style) {
        let context = FrameContent {
            preedit: FrameText {
                text: vec![65, 66, 67],
                attributes: vec![FrameAttribute {
                    kind: HIGHLIGHTED,
                    range: FrameRange {
                        start: 1,
                        end: 999,
                        cursor: -1,
                    },
                }],
            },
            candidates: vec![FrameText {
                text: vec![0x4e2d],
                ..Default::default()
            }],
            highlighted: 999,
            ..Default::default()
        };
        let status = FrameStatus {
            composing: true,
            ..Default::default()
        };
        let mut style = Style::default();
        style.values.font_point = 14;
        style.values.label_font_point = 12;
        style.values.comment_font_point = 12;
        style.values.margin_x = 6;
        style.values.margin_y = 6;
        (context, status, style)
    }
    #[test]
    fn malformed_ranges_and_missing_labels_have_bounded_geometry() {
        let (mut context, status, mut style) = input();
        context
            .candidates
            .resize(110, context.candidates[0].clone());
        for layout in [0, 1, 2] {
            style.values.layout_type = layout;
            let result = build_layout(
                &context,
                &status,
                &style,
                Rect::default(),
                &mut Measurements::default(),
            )
            .unwrap();
            assert_eq!(result.candidates.len(), MAX_CANDIDATES);
            assert!(result.size.width > 0 && result.size.height > 0);
        }
        style.values.layout_type = 99;
        assert!(
            build_layout(
                &context,
                &status,
                &style,
                Rect::default(),
                &mut Measurements::default()
            )
            .is_none()
        );
    }
    #[test]
    fn fullscreen_unresponsive_backend_terminates() {
        let (context, status, mut style) = input();
        style.values.layout_type = 3;
        let mut metrics = Measurements::default();
        let result = build_layout(
            &context,
            &status,
            &style,
            Rect {
                left: 0,
                top: 0,
                right: 400,
                bottom: 300,
            },
            &mut metrics,
        )
        .unwrap();
        assert_eq!(
            result.size,
            Extent {
                width: 400,
                height: 300
            }
        );
        assert!(metrics.resizes <= MAX_FULLSCREEN_PASSES);
    }
}
