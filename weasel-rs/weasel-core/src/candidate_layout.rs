#![forbid(unsafe_code)]
//! Platform-independent placement of already-measured candidates.
//! Font selection, shaping, DPI scaling and painting are outside this module.
//! Rectangles remain in physical pixels until the window adapter presents them.

pub use crate::ffi::layout_bridge::generated::{
    Alignment, Extent, LineMetrics, MeasuredCandidate, PlacedCandidate, Placement,
    PlacementOptions, Rect,
};

impl Rect {
    pub(crate) fn from_extent(x: i32, y: i32, extent: Extent) -> Self {
        Self {
            left: x,
            top: y,
            right: x + extent.width,
            bottom: y + extent.height,
        }
    }

    fn height(self) -> i32 {
        self.bottom - self.top
    }

    pub(crate) fn translate(&mut self, x: i32, y: i32) {
        self.left += x;
        self.right += x;
        self.top += y;
        self.bottom += y;
    }
}

#[derive(Clone, Copy)]
struct LineBox {
    baseline: i32,
    height: i32,
}

impl LineBox {
    fn for_options(options: &PlacementOptions) -> Self {
        if !options.automatic_line_box {
            return Self {
                baseline: 0,
                height: 0,
            };
        }
        let roles = [
            options.label_line,
            options.candidate_line,
            options.comment_line,
        ];
        let baseline = roles
            .iter()
            .map(|role| role.baseline)
            .max()
            .unwrap_or_default();
        let descent = roles
            .iter()
            .map(|role| role.height - role.baseline)
            .max()
            .unwrap_or_default();
        Self {
            baseline,
            height: baseline + descent,
        }
    }

    fn offset(self, role: LineMetrics, automatic: bool) -> i32 {
        if automatic {
            self.baseline - role.baseline
        } else {
            0
        }
    }
}

impl PlacementOptions {
    fn mark_offset(&self, index: usize) -> i32 {
        if self.reserve_mark_space || index == self.highlighted {
            self.mark_gap
        } else {
            0
        }
    }
}

fn align_offset(alignment: Alignment, extent: i32, text_extent: i32) -> i32 {
    match alignment {
        Alignment::Center => (extent - text_extent) / 2,
        Alignment::Bottom => extent - text_extent,
        _ => 0,
    }
}

fn align_individual(candidate: &mut PlacedCandidate, alignment: Alignment, height: i32) {
    for rect in [
        &mut candidate.label,
        &mut candidate.text,
        &mut candidate.comment,
    ] {
        rect.translate(0, align_offset(alignment, height, rect.height()));
    }
}

#[derive(Clone, Copy)]
struct Row {
    top: i32,
    height: i32,
    block_top: i32,
    block_bottom: i32,
}

impl Row {
    fn new(top: i32) -> Self {
        Self {
            top,
            height: 0,
            block_top: i32::MAX,
            block_bottom: 0,
        }
    }

    fn include(&mut self, candidate: &PlacedCandidate, stable_height: i32) {
        self.height = self.height.max(stable_height);
        for rect in [candidate.label, candidate.text, candidate.comment] {
            self.height = self.height.max(rect.bottom - self.top);
            self.block_top = self.block_top.min(rect.top);
            self.block_bottom = self.block_bottom.max(rect.bottom);
        }
    }
}

/// Place horizontal candidates into rows, preserving natural glyph widths.
/// The last cell in each row is stretched separately once the panel width
/// (including preedit, auxiliary text and minimum dimensions) is known.
pub fn place_horizontal(options: &PlacementOptions, measured: &[MeasuredCandidate]) -> Placement {
    let mut result = Placement {
        extent: options.initial_extent,
        candidates: Vec::with_capacity(measured.len()),
    };
    if measured.is_empty() {
        return result;
    }
    let line = LineBox::for_options(options);
    let origin = options.offset_x + options.margin_x;
    let mut cursor = origin;
    let mut row = Row::new(options.initial_extent.height);
    let mut rows = Vec::new();
    let mut max_width = 0;

    for (index, measurement) in measured.iter().enumerate() {
        if index != 0 {
            cursor += options.candidate_spacing;
        }
        let mark_offset = options.mark_offset(index);
        cursor += mark_offset;
        let mut item = PlacedCandidate::default();
        let role_top = |role| row.top + line.offset(role, options.automatic_line_box);
        item.label = Rect::from_extent(cursor, role_top(options.label_line), measurement.label);
        cursor += measurement.label.width + options.hilite_spacing;
        item.text = Rect::from_extent(cursor, role_top(options.candidate_line), measurement.text);
        cursor += measurement.text.width;
        let comment_top = role_top(options.comment_line);
        if measurement.comment_visible {
            cursor += options.hilite_spacing;
            item.comment = Rect::from_extent(cursor, comment_top, measurement.comment);
            cursor += measurement.comment.width;
        } else {
            let height = if options.automatic_line_box {
                options.comment_line.height
            } else {
                measurement.text.height
            };
            item.comment = Rect::from_extent(cursor, comment_top, Extent { width: 0, height });
        }

        let base_left = item.label.left - mark_offset;
        if options.max_width > 0
            && base_left > origin
            && item.comment.right - options.offset_x + options.margin_x > options.max_width
        {
            if let Some(previous) = result.candidates.last() {
                max_width = max_width.max(previous.comment.right);
            }
            let next_top = row.top + row.height + options.candidate_spacing;
            let x = origin + mark_offset - item.label.left;
            let y = next_top - row.top;
            for rect in [&mut item.label, &mut item.text, &mut item.comment] {
                rect.translate(x, y);
            }
            cursor = item.comment.right;
            rows.push(row);
            row = Row::new(next_top);
        }
        max_width = max_width.max(cursor);
        item.row = rows.len();
        row.include(&item, line.height);
        result.candidates.push(item);
    }
    result.extent.width = result.extent.width.max(max_width);
    result.extent.height = row.top + row.height - options.offset_y;
    rows.push(row);

    for (index, candidate) in result.candidates.iter_mut().enumerate() {
        let row = rows[candidate.row];
        candidate.bounds = Rect {
            left: candidate.label.left - options.mark_offset(index),
            top: row.top,
            right: candidate.comment.right,
            bottom: row.top + row.height,
        };
        if options.automatic_line_box {
            let shift = align_offset(
                options.alignment,
                row.height,
                row.block_bottom - row.block_top,
            );
            for rect in [
                &mut candidate.label,
                &mut candidate.text,
                &mut candidate.comment,
            ] {
                rect.translate(0, shift);
            }
        } else {
            align_individual(candidate, options.alignment, row.height);
        }
    }
    result
}

pub fn finish_horizontal(placement: &mut Placement, width: i32, margin_x: i32) {
    let mut candidates = placement.candidates.iter_mut().peekable();
    while let Some(candidate) = candidates.next() {
        if candidates
            .peek()
            .is_none_or(|next| next.row != candidate.row)
        {
            candidate.bounds.right = width - margin_x;
        }
    }
}

fn vertical_bounds(item: &PlacedCandidate, left: i32, right: i32) -> Rect {
    let mut top = item.text.top;
    let mut bottom = item.text.bottom;
    for rect in [item.label, item.comment] {
        if rect.height() > 0 {
            top = top.min(rect.top);
            bottom = bottom.max(rect.bottom);
        }
    }
    Rect {
        left,
        top,
        right,
        bottom,
    }
}

/// Place a horizontally-written vertical list. Reserve one common candidate
/// column width (and a comment column only when visible), not per-glyph space.
pub fn place_vertical(options: &PlacementOptions, measured: &[MeasuredCandidate]) -> Placement {
    let mut result = Placement {
        extent: options.initial_extent,
        candidates: Vec::with_capacity(measured.len()),
    };
    let line = LineBox::for_options(options);
    let mut comment_shift = 0;
    let mut max_candidate_width = 0;
    let mut max_comment_width = 0;
    let left = options.margin_x + options.offset_x;

    for (index, measurement) in measured.iter().enumerate() {
        if index != 0 {
            result.extent.height += options.candidate_spacing;
        }
        let top = result.extent.height;
        let mut cursor = options.margin_x + options.mark_gap;
        let mut height = line.height;
        let mut candidate_width = options.mark_gap;
        let mut item = PlacedCandidate {
            row: index,
            comment: measurement.previous_comment,
            ..Default::default()
        };

        let label_offset = line.offset(options.label_line, options.automatic_line_box);
        item.label = Rect::from_extent(cursor, top + label_offset, measurement.label);
        item.label.translate(options.offset_x, options.offset_y);
        if options.label_enabled {
            let width = measurement.label.width + options.hilite_spacing;
            cursor += width;
            candidate_width += width;
        }
        height = height.max(label_offset + measurement.label.height);

        let text_offset = line.offset(options.candidate_line, options.automatic_line_box);
        item.text = Rect::from_extent(cursor, top + text_offset, measurement.text);
        item.text.translate(options.offset_x, options.offset_y);
        if options.text_enabled {
            let width = measurement.text.width.max(options.minimum_text_width);
            cursor += width;
            candidate_width += width;
        }
        height = height.max(text_offset + measurement.text.height);
        max_candidate_width = max_candidate_width.max(candidate_width);

        if measurement.comment_visible {
            cursor += options.hilite_spacing;
            comment_shift = comment_shift.max(cursor);
            let offset = line.offset(options.comment_line, options.automatic_line_box);
            item.comment = Rect::from_extent(0, top + offset, measurement.comment);
            item.comment.translate(options.offset_x, options.offset_y);
            let width = measurement.comment.width.max(options.minimum_comment_width);
            cursor += width;
            height = height.max(offset + measurement.comment.height);
            max_comment_width = max_comment_width.max(width);
        }
        if !options.automatic_line_box {
            align_individual(&mut item, options.alignment, height);
        }
        let right = result.extent.width - options.margin_x + options.offset_x;
        item.bounds = if options.automatic_line_box {
            Rect {
                left,
                top: top + options.offset_y,
                right,
                bottom: top + options.offset_y + height,
            }
        } else {
            vertical_bounds(&item, left, right)
        };
        result.extent.width = result.extent.width.max(cursor);
        result.extent.height += height;
        result.candidates.push(item);
    }

    let content_width = max_candidate_width.max(comment_shift + max_comment_width);
    result.extent.width = result
        .extent
        .width
        .max(content_width + 2 * options.margin_x);
    let right = result.extent.width - options.margin_x + options.offset_x;
    for item in &mut result.candidates {
        item.comment.translate(options.margin_x + comment_shift, 0);
        item.bounds = if options.automatic_line_box {
            Rect {
                left,
                right,
                ..item.bounds
            }
        } else {
            vertical_bounds(item, left, right)
        };
    }
    result
}

/// Extend the list to the final panel width after native status-icon placement.
pub fn finish_vertical(placement: &mut Placement, width: i32, options: &PlacementOptions) {
    for item in &mut placement.candidates {
        let right = item
            .bounds
            .right
            .max(item.bounds.left - options.margin_x + width - options.margin_x);
        item.comment.translate(right - item.bounds.right, 0);
        item.bounds.right = right;
        if options.right_to_left {
            item.label.translate(right - item.label.right, 0);
            item.text
                .translate(item.label.left - options.spacing - item.text.right, 0);
            item.comment
                .translate(item.bounds.left - item.comment.left, 0);
        }
    }
}

/// Columns for true vertical writing (with optional wrapping). This uses the
/// same measured glyph extents as the horizontal-writing solvers; it does not
/// rotate or reshape text itself.
pub fn place_vertical_text(
    options: &PlacementOptions,
    measured: &[MeasuredCandidate],
) -> Placement {
    let mut placement = if options.vertical_text_wrap {
        place_wrapped_vertical_text(options, measured)
    } else {
        place_unwrapped_vertical_text(options, measured)
    };
    if !options.vertical_text_left_to_right {
        reverse_columns(options, &mut placement);
    }
    placement
}

fn align_vertical_text(item: &mut PlacedCandidate, options: &PlacementOptions, width: i32) {
    let alignment = match (options.alignment, options.vertical_text_left_to_right) {
        (Alignment::Center, _) => Alignment::Center,
        (Alignment::Bottom, true) | (Alignment::Top, false) => Alignment::Bottom,
        _ => Alignment::Top,
    };
    for rect in [&mut item.label, &mut item.text, &mut item.comment] {
        rect.translate(align_offset(alignment, width, rect.right - rect.left), 0);
    }
}

fn place_unwrapped_vertical_text(
    options: &PlacementOptions,
    measured: &[MeasuredCandidate],
) -> Placement {
    let mut result = Placement {
        extent: options.initial_extent,
        candidates: Vec::with_capacity(measured.len()),
    };
    let mut cursor = result.extent.width;
    let mut max_content_height = 0;
    let mut max_comment_height = 0;
    for (index, measurement) in measured.iter().enumerate() {
        let mut top = options.offset_y + options.margin_y + options.mark_gap;
        let label = Rect::from_extent(cursor, top, measurement.label);
        if options.label_enabled {
            top += measurement.label.height;
        }
        max_content_height = max_content_height.max(top);
        if options.label_enabled {
            top += options.hilite_spacing;
        }
        let text = Rect::from_extent(cursor, top, measurement.text);
        if options.text_enabled {
            top += measurement.text.height;
        }
        max_content_height = max_content_height.max(top);
        let comment = Rect::from_extent(
            cursor,
            0,
            if measurement.comment_visible {
                measurement.comment
            } else {
                Extent::default()
            },
        );
        max_comment_height = max_comment_height.max(comment.height());
        let width = measurement
            .label
            .width
            .max(measurement.text.width)
            .max(comment.right - comment.left);
        result.candidates.push(PlacedCandidate {
            bounds: Rect::from_extent(cursor, 0, Extent { width, height: 0 }),
            label,
            text,
            comment,
            row: index,
        });
        cursor += width + options.candidate_spacing;
    }
    if !measured.is_empty() {
        cursor -= options.candidate_spacing;
    }
    result.extent.width = result.extent.width.max(cursor) + options.margin_x;

    for item in &mut result.candidates {
        let width = item.bounds.right - item.bounds.left;
        align_vertical_text(item, options, width);
        item.comment
            .translate(0, max_content_height + options.hilite_spacing);
        item.bounds = Rect {
            left: item.label.left.min(item.text.left).min(item.comment.left),
            right: item
                .label
                .right
                .max(item.text.right)
                .max(item.comment.right),
            top: item.label.top - options.mark_gap,
            bottom: item.comment.top + max_comment_height,
        };
    }
    if let Some(first) = result.candidates.first() {
        result.extent.height = result
            .extent
            .height
            .max(options.offset_y + first.bounds.height() + options.margin_y);
        if first.bounds.top - options.margin_y + result.extent.height > first.bounds.bottom {
            let bottom =
                first.bounds.top - options.offset_y - options.margin_y + result.extent.height;
            for item in &mut result.candidates {
                item.bounds.bottom = bottom;
            }
        }
    }
    result
}

#[derive(Clone, Copy)]
struct Column {
    left: i32,
    width: i32,
}

fn place_wrapped_vertical_text(
    options: &PlacementOptions,
    measured: &[MeasuredCandidate],
) -> Placement {
    let mut result = Placement {
        extent: options.initial_extent,
        candidates: Vec::with_capacity(measured.len()),
    };
    if measured.is_empty() {
        return result;
    }
    let origin = options.offset_y + options.margin_y;
    let mut cursor = origin;
    let mut column = Column {
        left: options.initial_extent.width,
        width: 0,
    };
    let mut columns = Vec::new();
    let mut max_height = 0;
    for (index, measurement) in measured.iter().enumerate() {
        if index != 0 {
            cursor += options.candidate_spacing;
        }
        // True vertical writing historically reserves the mark only on the
        // highlighted entry when wrapping, irrespective of horizontal policy.
        let mark = if index == options.highlighted {
            options.mark_gap
        } else {
            0
        };
        cursor += mark;
        let label_size = Extent {
            width: measurement.label.width,
            height: if options.label_enabled {
                measurement.label.height
            } else {
                0
            },
        };
        let text_size = Extent {
            width: measurement.text.width,
            height: if options.text_enabled {
                measurement.text.height
            } else {
                0
            },
        };
        let label = Rect::from_extent(column.left, cursor, label_size);
        cursor += label_size.height + options.hilite_spacing;
        let text = Rect::from_extent(column.left, cursor, text_size);
        cursor += text_size.height;
        let mut candidate_height = label_size.height
            + if options.text_enabled {
                text_size.height + options.hilite_spacing
            } else {
                0
            };
        let comment = if measurement.comment_visible {
            cursor += options.hilite_spacing;
            let rect = Rect::from_extent(column.left, cursor, measurement.comment);
            cursor += measurement.comment.height;
            candidate_height += measurement.comment.height + options.hilite_spacing;
            rect
        } else {
            Rect::from_extent(
                column.left,
                cursor,
                Extent {
                    width: text_size.width,
                    height: 0,
                },
            )
        };
        let mut item = PlacedCandidate {
            label,
            text,
            comment,
            ..Default::default()
        };
        if options.max_height > 0
            && label.top - mark > origin
            && comment.bottom - options.offset_y + options.margin_y > options.max_height
        {
            if let Some(previous) = result.candidates.last() {
                max_height = max_height.max(previous.comment.bottom);
            }
            cursor = origin + mark;
            let x = column.width + options.candidate_spacing;
            let y = cursor - item.label.top;
            for rect in [&mut item.label, &mut item.text, &mut item.comment] {
                rect.translate(x, y);
            }
            max_height = max_height.max(item.comment.bottom);
            columns.push(column);
            column = Column {
                left: column.left + x,
                width: 0,
            };
            cursor += candidate_height;
        } else {
            max_height = max_height.max(cursor);
        }
        column.width = column
            .width
            .max(item.label.right - item.label.left)
            .max(item.text.right - item.text.left)
            .max(item.comment.right - item.comment.left);
        item.row = columns.len();
        result.candidates.push(item);
    }
    columns.push(column);
    result.extent.width = column.left + column.width - options.offset_x;
    result.extent.height = result.extent.height.max(max_height);

    for (index, item) in result.candidates.iter_mut().enumerate() {
        let col = columns[item.row];
        let mark = if index == options.highlighted {
            options.mark_gap
        } else {
            0
        };
        item.bounds = Rect {
            left: col.left,
            right: col.left + col.width,
            top: item.label.top - mark,
            bottom: item.comment.bottom,
        };
        align_vertical_text(item, options, col.width);
    }
    let mut items = result.candidates.iter_mut().peekable();
    while let Some(item) = items.next() {
        if items.peek().is_none_or(|next| next.row != item.row) {
            item.bounds.bottom = result.extent.height;
        }
    }
    result
}

fn reverse_columns(options: &PlacementOptions, placement: &mut Placement) {
    let Some(first) = placement.candidates.first() else {
        return;
    };
    let mut next_left = if options.rtl_origin_present {
        options.rtl_origin
    } else {
        first.bounds.left
    };
    let mut end = placement.candidates.len();
    while end > 0 {
        let row = placement.candidates[end - 1].row;
        let mut start = end - 1;
        while start > 0 && placement.candidates[start - 1].row == row {
            start -= 1;
        }
        let offset = next_left - placement.candidates[start].bounds.left;
        for item in &mut placement.candidates[start..end] {
            for rect in [
                &mut item.bounds,
                &mut item.label,
                &mut item.text,
                &mut item.comment,
            ] {
                rect.translate(offset, 0);
            }
        }
        next_left = placement.candidates[start].bounds.right + options.candidate_spacing;
        end = start;
    }
}

pub fn finish_vertical_text(placement: &mut Placement, height: i32, margin_y: i32) {
    for item in &mut placement.candidates {
        let bottom = item.bounds.bottom.max(height - margin_y);
        item.comment.translate(0, bottom - item.comment.bottom);
        item.bounds.bottom = bottom;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options() -> PlacementOptions {
        PlacementOptions {
            initial_extent: Extent {
                width: 10,
                height: 10,
            },
            offset_x: 2,
            offset_y: 2,
            margin_x: 8,
            margin_y: 8,
            spacing: 5,
            candidate_spacing: 4,
            hilite_spacing: 3,
            max_width: 0,
            max_height: 0,
            mark_gap: 6,
            highlighted: 0,
            reserve_mark_space: true,
            automatic_line_box: true,
            alignment: Alignment::Top,
            label_line: LineMetrics {
                height: 12,
                baseline: 8,
            },
            candidate_line: LineMetrics {
                height: 20,
                baseline: 15,
            },
            comment_line: LineMetrics {
                height: 16,
                baseline: 11,
            },
            label_enabled: true,
            text_enabled: true,
            minimum_text_width: 25,
            minimum_comment_width: 20,
            right_to_left: false,
            vertical_text_left_to_right: true,
            vertical_text_wrap: false,
            rtl_origin_present: false,
            rtl_origin: 0,
        }
    }

    fn candidate(width: i32) -> MeasuredCandidate {
        MeasuredCandidate {
            label: Extent {
                width: 8,
                height: 12,
            },
            text: Extent { width, height: 20 },
            ..Default::default()
        }
    }

    #[test]
    fn horizontal_uses_natural_width_and_shared_baseline() {
        let measured = [candidate(10), candidate(30)];
        let placement = place_horizontal(&options(), &measured);
        let [first, second] = placement.candidates.as_slice() else {
            panic!("expected two candidates")
        };
        assert_eq!(first.text.right - first.text.left, 10);
        assert_eq!(second.text.right - second.text.left, 30);
        assert_eq!(first.label.top + 8, first.text.top + 15);
        assert_eq!(first.text.top, second.text.top);
    }

    #[test]
    fn horizontal_wraps_and_stretches_each_row() {
        let mut options = options();
        options.max_width = 50;
        let mut placement = place_horizontal(&options, &[candidate(20), candidate(20)]);
        assert_eq!(placement.candidates[0].row, 0);
        assert_eq!(placement.candidates[1].row, 1);
        assert!(placement.candidates[1].bounds.top > placement.candidates[0].bounds.bottom);
        finish_horizontal(&mut placement, 70, options.margin_x);
        assert!(
            placement
                .candidates
                .iter()
                .all(|item| item.bounds.right == 62)
        );
    }

    #[test]
    fn vertical_floor_does_not_change_glyph_width() {
        let options = options();
        let narrow = place_vertical(&options, &[candidate(10), candidate(20)]);
        let wider = place_vertical(&options, &[candidate(23), candidate(20)]);
        assert_eq!(narrow.extent, wider.extent);
        assert_eq!(
            narrow.candidates[0].text.right - narrow.candidates[0].text.left,
            10
        );
        let long = place_vertical(&options, &[candidate(50)]);
        assert!(long.extent.width > narrow.extent.width);
    }

    #[test]
    fn vertical_right_to_left_positions_columns_after_final_width() {
        let mut options = options();
        options.right_to_left = true;
        let mut placement = place_vertical(&options, &[candidate(10)]);
        finish_vertical(&mut placement, 100, &options);
        let item = placement.candidates[0];
        assert_eq!(item.label.right, item.bounds.right);
        assert_eq!(item.text.right, item.label.left - options.spacing);
        assert_eq!(item.comment.left, item.bounds.left);
    }
}
