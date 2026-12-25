#![forbid(unsafe_code)]
//! Geometry shared by all candidate layouts. Inputs are already measured in
//! physical pixels; there are no window handles, DirectWrite objects or I/O.

use crate::candidate::layout::{Extent, Rect};
pub use crate::ffi::layout_bridge::generated::{
    BlockPlacement, ChromeOptions, MarkGeometry, PageButtons, SegmentRects, TextSegments,
};

impl ChromeOptions {
    fn icon_offset(self, extent: i32) -> i32 {
        if self.show_icon && self.icon_size >= extent {
            (self.icon_size - extent) / 2
        } else {
            0
        }
    }
}

pub fn inline_block(
    options: &ChromeOptions,
    mut extent: Extent,
    size: Extent,
    page: Extent,
    base_coord: i32,
    preedit: bool,
) -> BlockPlacement {
    let rect = if options.vertical_text {
        let across = if preedit {
            size.width.max(page.width)
        } else {
            size.width
        };
        // Wrapped vertical writing uses only the auxiliary's own advance.
        let extra = if preedit {
            page.height
        } else if options.wrapped {
            0
        } else {
            size.height
        };
        let offset = options.icon_offset(across);
        let rect = Rect::from_extent(extent.width + offset, base_coord, size);
        extent.width += size.width + offset * 2 + options.spacing;
        extent.height = extent
            .height
            .max(options.offset_y + options.margin_y + size.height + extra);
        if options.show_icon && preedit {
            extent.height += options.icon_size;
        }
        rect
    } else {
        let across = if preedit {
            size.height.max(page.height)
        } else {
            size.height
        };
        let offset = options.icon_offset(across);
        let rect = Rect::from_extent(base_coord, extent.height + offset, size);
        extent.height += size.height + offset * 2 + options.spacing;
        extent.width = extent
            .width
            .max(options.margin_x * 2 + size.width + if preedit { page.width } else { 0 });
        if options.show_icon && preedit {
            extent.width += options.icon_size;
        }
        rect
    };
    BlockPlacement { extent, rect }
}

pub fn status_icon(
    options: &ChromeOptions,
    mut extent: Extent,
    preedit: Rect,
    auxiliary: Rect,
    previous_icon: Rect,
) -> BlockPlacement {
    let mut rect = previous_icon;
    if options.show_icon {
        let header = [preedit, auxiliary]
            .into_iter()
            .find(|rect| *rect != Rect::default());
        let size = options.icon_size;
        let square = Extent {
            width: size,
            height: size,
        };
        if options.vertical_text {
            let (top, middle) = header.map_or((0, 0), |rect| {
                (rect.bottom + options.spacing, (rect.left + rect.right) / 2)
            });
            if top != 0 && middle != 0 {
                let aligned = extent.height - options.margin_y - size;
                let top = if top > aligned {
                    extent.height = top + size + options.margin_y;
                    top
                } else {
                    aligned
                };
                // Preserve the native renderer's odd-sized icon alignment.
                rect = Rect {
                    left: middle - size / 2 + 1,
                    top,
                    right: middle + size / 2 + 1,
                    bottom: top + size + 1,
                };
            } else {
                rect = Rect::from_extent(options.offset_x, options.offset_y, square);
                extent.width = size;
                extent.height = size + if options.wrapped { options.offset_y } else { 0 };
            }
        } else {
            let (left, middle) = header.map_or((0, 0), |rect| {
                (rect.right + options.spacing, (rect.top + rect.bottom) / 2)
            });
            if left != 0 && middle != 0 {
                let aligned = extent.width - options.margin_x - size;
                let left = if left > aligned {
                    extent.width = left + size + options.margin_x;
                    left
                } else {
                    aligned
                };
                rect = Rect {
                    left,
                    top: middle - size / 2 + 1,
                    right: left + size,
                    bottom: middle + size / 2 + 1,
                };
            } else {
                rect = Rect::from_extent(options.offset_x, options.offset_y, square);
                extent = square;
            }
        }
    }
    if options.fullscreen {
        rect.translate(-options.border, -options.border);
    }
    BlockPlacement { extent, rect }
}

pub fn page_extent(options: &ChromeOptions, previous: Extent, next: Extent) -> Extent {
    if options.vertical_text {
        Extent {
            width: previous.width.max(next.width),
            height: previous.height
                + next.height
                + options.hilite_spacing
                + options.hilite_padding_y * 2,
        }
    } else {
        Extent {
            width: previous.width
                + next.width
                + options.hilite_spacing
                + options.hilite_padding_x * 2,
            height: previous.height.max(next.height),
        }
    }
}

pub fn page_buttons(
    options: &ChromeOptions,
    size: Extent,
    preedit: Rect,
    page: Extent,
    previous: Extent,
    next: Extent,
) -> PageButtons {
    let (mut previous, mut next) = if options.vertical_text {
        let top = size.height - options.offset_y - options.margin_y + options.hilite_padding_y
            - page.height;
        let left = (preedit.left + preedit.right) / 2 - previous.width / 2;
        let first = Rect::from_extent(left, top, previous);
        let second = Rect::from_extent(left, first.bottom + options.hilite_spacing, next);
        (first, second)
    } else {
        let left = size.width - options.offset_x - options.margin_x + options.hilite_padding_x
            - page.width;
        let top = (preedit.top + preedit.bottom) / 2 - previous.height / 2;
        let first = Rect::from_extent(left, top, previous);
        let second = Rect::from_extent(first.right + options.hilite_spacing, top, next);
        (first, second)
    };
    if options.show_icon {
        let (x, y) = if options.vertical_text {
            (0, -options.icon_size)
        } else {
            (-options.icon_size, 0)
        };
        previous.translate(x, y);
        next.translate(x, y);
    }
    PageButtons { previous, next }
}

pub fn text_extent(segments: TextSegments, vertical: bool, spacing: i32) -> Extent {
    let TextSegments {
        before,
        highlighted,
        after,
    } = segments;
    let [width, height] = if vertical {
        [
            before.width.max(highlighted.width).max(after.width).max(0),
            [before.height, highlighted.height]
                .into_iter()
                .map(|v| v + if v > 0 { spacing } else { 0 })
                .sum::<i32>()
                + after.height,
        ]
    } else {
        [
            [before.width, highlighted.width]
                .into_iter()
                .map(|v| v + if v > 0 { spacing } else { 0 })
                .sum::<i32>()
                + after.width,
            before
                .height
                .max(highlighted.height)
                .max(after.height)
                .max(0),
        ]
    };
    Extent { width, height }
}

pub fn text_segment_rects(
    base: Rect,
    segments: TextSegments,
    vertical: bool,
    spacing: i32,
) -> SegmentRects {
    let (mut x, mut y) = (base.left, base.top);
    let mut place = |size: Extent| {
        if size.width <= 0 || size.height <= 0 {
            return Rect::default();
        }
        if vertical {
            let rect = Rect {
                left: base.left,
                top: y,
                right: base.right,
                bottom: y + size.height,
            };
            y += size.height + spacing;
            rect
        } else {
            let rect = Rect {
                left: x,
                top: base.top,
                right: x + size.width,
                bottom: base.bottom,
            };
            x += size.width + spacing;
            rect
        }
    };
    SegmentRects {
        before: place(segments.before),
        highlighted: place(segments.highlighted),
        after: place(segments.after),
    }
}

pub fn mark_geometry(
    size: Extent,
    custom: bool,
    vertical: bool,
    explicit_spacing: bool,
    line_spacing: i32,
    hilite_spacing: i32,
) -> MarkGeometry {
    let (mut width, mut height) = (size.width, size.height);
    if !custom {
        let mut thickness = if vertical { width / 7 } else { height / 7 };
        if explicit_spacing {
            thickness = (thickness as f32 / (line_spacing as f32 / 100.0)) as i32;
        }
        thickness = thickness.max(6);
        if vertical {
            height = thickness;
        } else {
            width = thickness;
        }
    }
    MarkGeometry {
        width,
        height,
        gap: if vertical { height } else { width } + if custom { hilite_spacing } else { 0 },
    }
}

// Rounded boundary policy is independent of the graphics API. The native
// adapter provides only the shape-containment queries used by this policy.
pub use crate::ffi::layout_bridge::generated::{
    Corners, FontFit, FontSizes, PanelInsets, RoundingInput, RoundingOptions, WritingLayout,
};

impl Corners {
    fn new(values: [bool; 4], hemispherical: bool) -> Self {
        let [top_left, bottom_left, top_right, bottom_right] = values;
        Self {
            top_left,
            bottom_left,
            top_right,
            bottom_right,
            hemispherical,
        }
    }

    fn invert(&mut self) {
        self.top_left = !self.top_left;
        self.bottom_left = !self.bottom_left;
        self.top_right = !self.top_right;
        self.bottom_right = !self.bottom_right;
    }
}

pub fn corner_policy(
    options: &RoundingOptions,
    mut text: Corners,
    candidates: &mut [RoundingInput],
) -> Corners {
    let inline = options.inline_preedit;
    let overflow = options.text_overflow;
    let empty = candidates.is_empty();
    if !inline {
        let values = if !overflow {
            [true; 4]
        } else if options.layout == WritingLayout::VerticalText {
            [empty, false, true, false]
        } else {
            [true, empty, false, false]
        };
        text = Corners::new(values, overflow);
        if options.reverse_vertical_text {
            std::mem::swap(&mut text.top_left, &mut text.top_right);
        }
    }
    if empty {
        return text;
    }
    if overflow || options.first_overflow {
        let count = candidates.len();
        for (index, item) in candidates.iter_mut().enumerate() {
            let first = index == 0;
            let last = index + 1 == count;
            let values = match (options.layout, inline, first, last) {
                (_, true, true, true) => [true; 4],
                (WritingLayout::HorizontalList, false, true, true) => [false, true, false, true],
                (WritingLayout::HorizontalList, false, true, false) => [false, true, false, false],
                (WritingLayout::HorizontalList, false, false, true) => [false, false, false, true],
                (WritingLayout::HorizontalList, true, true, false) => [true, true, false, false],
                (WritingLayout::HorizontalList, true, false, true) => [false, false, true, true],
                (WritingLayout::VerticalText, false, true, true) => [false, false, true, true],
                (WritingLayout::VerticalText, true, true, false) => [false, false, true, true],
                (WritingLayout::VerticalText, _, false, true) => [true, true, false, false],
                (WritingLayout::VerticalList, false, _, true) => [false, true, false, true],
                (WritingLayout::VerticalList, true, true, false) => [true, false, true, false],
                (WritingLayout::VerticalList, true, false, true) => [false, true, false, true],
                _ => [false; 4],
            };
            item.corners = Corners::new(values, item.overflow);
        }
        if options.reverse_vertical_text && count > 1 {
            if inline {
                candidates[0].corners.invert();
            }
            candidates[count - 1].corners.invert();
        }
    }
    let count = candidates.len();
    let last_row = candidates[count - 1].row;
    if options.layout == WritingLayout::HorizontalList && last_row != 0 {
        candidates[0].corners.bottom_left = !candidates[0].corners.hemispherical;
        candidates[count - 1].corners.top_right = !candidates[count - 1].corners.hemispherical;
        for index in 1..count {
            let row = candidates[index].row;
            let previous = candidates[index - 1].row;
            if candidates[index].corners.hemispherical && previous + 1 == row {
                if row == last_row {
                    candidates[index].corners.bottom_left = true;
                }
                candidates[index - 1].corners.top_right =
                    (previous == 0 && inline) || !candidates[index - 1].corners.hemispherical;
            }
        }
    }
    // Wrapped vertical writing has its own edge policy. Unlike the historical
    // simple-column adjustment, this direction also applies to fullscreen.
    if options.vertical_text_wrap && options.layout == WritingLayout::VerticalText {
        let hemi = candidates[0].corners.hemispherical;
        for index in 0..count {
            let row = candidates[index].row;
            let starts_last_row = row == last_row
                && last_row > 0
                && index > 0
                && candidates[index - 1].row + 1 == last_row;
            let ends_first_row =
                row == 0 && last_row > 0 && index + 1 < count && candidates[index + 1].row == 1;
            let corners = &mut candidates[index].corners;
            corners.hemispherical = hemi;
            if !hemi {
                continue;
            }
            if options.vertical_text_left_to_right {
                if row == last_row {
                    corners.top_right = false;
                    corners.bottom_right = false;
                }
                if row == 0 {
                    corners.top_left = false;
                    corners.bottom_left = false;
                }
                if index == 0 {
                    corners.top_left = inline;
                    if last_row == 0 {
                        corners.top_right = true;
                    }
                }
                if index + 1 == count {
                    corners.bottom_right = true;
                    if last_row == 0 {
                        corners.bottom_left = inline;
                    }
                }
                if starts_last_row {
                    corners.top_right = true;
                }
                if ends_first_row {
                    corners.bottom_left = inline;
                }
            } else {
                if row == 0 {
                    corners.top_right = false;
                    corners.bottom_right = false;
                }
                if row == last_row {
                    corners.top_left = false;
                    corners.bottom_left = false;
                }
                if index == 0 {
                    corners.top_right = inline;
                    if last_row == 0 {
                        corners.top_left = true;
                    }
                }
                if index + 1 == count {
                    corners.bottom_left = true;
                    if last_row == 0 {
                        corners.bottom_right = inline;
                    }
                }
                if starts_last_row {
                    corners.top_left = true;
                }
                if ends_first_row {
                    corners.bottom_right = inline;
                }
            }
        }
    }
    text
}

pub fn fit_fonts(available: Extent, used: Extent, mut points: FontSizes, mut step: i32) -> FontFit {
    if step == 0 {
        return FontFit {
            points,
            step,
            resize: false,
        };
    }
    if used.width > available.width || used.height > available.height {
        if step > 0 {
            step = -(step >> 1);
        }
    } else if used.width <= available.width * 31 / 32 && used.height <= available.height * 31 / 32 {
        if step < 0 {
            step = -step >> 1;
        }
    } else {
        return FontFit {
            points,
            step,
            resize: false,
        };
    }
    points.label = (points.label + step).max(1);
    points.candidate = (points.candidate + step).max(1);
    points.comment = (points.comment + step).max(1);
    FontFit {
        points,
        step,
        resize: true,
    }
}

pub fn panel_insets(
    margin: Extent,
    padding: Extent,
    shadow_offset: Extent,
    shadow_radius: i32,
    border: i32,
) -> PanelInsets {
    let mut offset = Extent::default();
    if shadow_radius != 0 {
        offset.width = shadow_offset.width.abs() + shadow_radius * 2;
        offset.height = shadow_offset.height.abs() + shadow_radius * 2;
        if shadow_offset != Extent::default() {
            offset.width -= shadow_radius / 2;
            offset.height -= shadow_radius / 2;
        }
    }
    PanelInsets {
        margin_x: margin.width.abs().max(padding.width),
        margin_y: margin.height.abs().max(padding.height),
        offset_x: offset.width + border * 2,
        offset_y: offset.height + border * 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_shadow_and_margin_insets() {
        let result = panel_insets(
            Extent {
                width: -8,
                height: 3,
            },
            Extent {
                width: 4,
                height: 5,
            },
            Extent {
                width: -2,
                height: 3,
            },
            4,
            1,
        );
        assert_eq!(
            result,
            PanelInsets {
                margin_x: 8,
                margin_y: 5,
                offset_x: 10,
                offset_y: 11
            }
        );
    }

    #[test]
    fn full_screen_fit_retains_relative_font_sizes() {
        let available = Extent {
            width: 100,
            height: 100,
        };
        let points = FontSizes {
            label: 10,
            candidate: 14,
            comment: 12,
        };
        let grow = fit_fonts(
            available,
            Extent {
                width: 30,
                height: 30,
            },
            points,
            8,
        );
        assert!(grow.resize);
        assert_eq!(grow.points.candidate, 22);
        let shrink = fit_fonts(
            available,
            Extent {
                width: 120,
                height: 80,
            },
            grow.points,
            grow.step,
        );
        assert_eq!(shrink.step, -4);
        assert_eq!(shrink.points.candidate - shrink.points.label, 4);
        let done = fit_fonts(
            available,
            Extent {
                width: 99,
                height: 99,
            },
            shrink.points,
            shrink.step,
        );
        assert!(!done.resize);
    }

    #[test]
    fn highlighted_segments_keep_their_measured_advances() {
        let segments = TextSegments {
            before: Extent {
                width: 10,
                height: 12,
            },
            highlighted: Extent {
                width: 20,
                height: 15,
            },
            after: Extent::default(),
        };
        assert_eq!(
            text_extent(segments, false, 3),
            Extent {
                width: 36,
                height: 15
            }
        );
        let base = Rect {
            left: 5,
            top: 7,
            right: 41,
            bottom: 22,
        };
        let rects = text_segment_rects(base, segments, false, 3);
        assert_eq!(rects.highlighted.left, 18);
        assert_eq!(rects.highlighted.right, 38);
        assert_eq!(rects.after, Rect::default());
    }

    #[test]
    fn wrapped_columns_apply_directional_corner_policy() {
        let mut candidates = [
            RoundingInput {
                row: 0,
                overflow: true,
                ..Default::default()
            },
            RoundingInput {
                row: 1,
                overflow: true,
                ..Default::default()
            },
        ];
        let options = RoundingOptions {
            layout: WritingLayout::VerticalText,
            inline_preedit: true,
            reverse_vertical_text: true,
            vertical_text_left_to_right: true,
            vertical_text_wrap: true,
            text_overflow: false,
            first_overflow: true,
        };
        corner_policy(&options, Corners::new([true; 4], false), &mut candidates);
        assert!(candidates[0].corners.top_left);
        assert!(candidates[1].corners.top_right);
        assert!(candidates[1].corners.bottom_right);
    }
}
