//! Lossless projection between the protobuf snapshot and owned core values.
#[cfg(any(feature = "independent-renderer", test))]
use weasel_core::candidate::frame::{FrameAttribute, FrameRange};
use weasel_core::{
    Style,
    candidate::{
        frame::{
            FrameContent, FrameLayout, FrameStatus, FrameText, FrameTextGeometry, PointerPoint,
        },
        layout::Rect,
        path::Corners,
    },
};
use weasel_ipc::render::wire::{self, RenderSnapshot, StyleSnapshot};
#[cfg(any(feature = "independent-renderer", test))]
fn text(value: Option<&wire::Text>) -> Result<FrameText, String> {
    let Some(value) = value else {
        return Ok(FrameText::default());
    };
    let units = wire::decode_utf16le(&value.units).ok_or("invalid UTF-16LE")?;
    if units.len() > 2048 {
        return Err("candidate text exceeds rendering limit".into());
    }
    let attributes = value
        .attributes
        .iter()
        .map(|a| FrameAttribute {
            range: FrameRange {
                start: a.start,
                end: a.end,
                cursor: a.cursor,
            },
            kind: a.kind,
        })
        .collect();
    Ok(FrameText {
        text: units,
        attributes,
    })
}
#[cfg(any(feature = "independent-renderer", test))]
fn utf16(value: &[u8]) -> Result<Vec<u16>, String> {
    wire::decode_utf16le(value).ok_or_else(|| "invalid UTF-16LE".into())
}
#[cfg(any(feature = "independent-renderer", test))]
fn rect(value: wire::Rect) -> Rect {
    Rect {
        left: value.left,
        top: value.top,
        right: value.right,
        bottom: value.bottom,
    }
}
#[cfg(any(feature = "independent-renderer", test))]
pub(crate) fn checked_rect(value: Option<wire::Rect>) -> Result<Rect, String> {
    let value = value.ok_or("missing screen rectangle")?;
    if [value.left, value.top, value.right, value.bottom]
        .into_iter()
        .any(|n| n.abs_diff(0) > 1_000_000)
        || value.right.abs_diff(value.left) > 32768
        || value.bottom.abs_diff(value.top) > 32768
    {
        return Err("screen rectangle exceeds rendering limits".into());
    }
    Ok(rect(value))
}
#[cfg(any(feature = "independent-renderer", test))]
fn convert_style(source: &StyleSnapshot) -> Result<Style, String> {
    let mut style = Style::default();
    style.values.font_point = source.font_point;
    style.values.label_font_point = source.label_font_point;
    style.values.comment_font_point = source.comment_font_point;
    style.values.candidate_abbreviate_length = source.candidate_abbreviate_length;
    style.values.baseline = source.baseline;
    style.values.linespacing = source.linespacing;
    style.values.min_width = source.min_width;
    style.values.max_width = source.max_width;
    style.values.min_height = source.min_height;
    style.values.max_height = source.max_height;
    style.values.border = source.border;
    style.values.margin_x = source.margin_x;
    style.values.margin_y = source.margin_y;
    style.values.spacing = source.spacing;
    style.values.candidate_spacing = source.candidate_spacing;
    style.values.hilite_spacing = source.hilite_spacing;
    style.values.hilite_padding_x = source.hilite_padding_x;
    style.values.hilite_padding_y = source.hilite_padding_y;
    style.values.round_corner = source.round_corner;
    style.values.round_corner_ex = source.round_corner_ex;
    style.values.shadow_radius = source.shadow_radius;
    style.values.shadow_offset_x = source.shadow_offset_x;
    style.values.shadow_offset_y = source.shadow_offset_y;
    style.values.inline_preedit = source.inline_preedit;
    style.values.display_tray_icon = source.display_tray_icon;
    style.values.ascii_tip_follow_cursor = source.ascii_tip_follow_cursor;
    style.values.paging_on_scroll = source.paging_on_scroll;
    style.values.enhanced_position = source.enhanced_position;
    style.values.click_to_capture = source.click_to_capture;
    style.values.vertical_text_left_to_right = source.vertical_text_left_to_right;
    style.values.vertical_text_with_wrap = source.vertical_text_with_wrap;
    style.values.vertical_right_to_left = source.vertical_right_to_left;
    style.values.vertical_auto_reverse = source.vertical_auto_reverse;
    style.values.reserve_mark_space = source.reserve_mark_space;
    style.values.layout_type = source.layout_type;
    style.values.align_type = source.align_type;
    style.values.hover_type = source.hover_type;
    style.values.antialias_mode = source.antialias_mode;
    style.values.preedit_type = source.preedit_type;
    style.values.text_color = source.text_color;
    style.values.candidate_text_color = source.candidate_text_color;
    style.values.candidate_back_color = source.candidate_back_color;
    style.values.candidate_shadow_color = source.candidate_shadow_color;
    style.values.candidate_border_color = source.candidate_border_color;
    style.values.label_text_color = source.label_text_color;
    style.values.comment_text_color = source.comment_text_color;
    style.values.back_color = source.back_color;
    style.values.shadow_color = source.shadow_color;
    style.values.border_color = source.border_color;
    style.values.hilited_text_color = source.hilited_text_color;
    style.values.hilited_back_color = source.hilited_back_color;
    style.values.hilited_shadow_color = source.hilited_shadow_color;
    style.values.hilited_candidate_text_color = source.hilited_candidate_text_color;
    style.values.hilited_candidate_back_color = source.hilited_candidate_back_color;
    style.values.hilited_candidate_shadow_color = source.hilited_candidate_shadow_color;
    style.values.hilited_candidate_border_color = source.hilited_candidate_border_color;
    style.values.hilited_label_text_color = source.hilited_label_text_color;
    style.values.hilited_comment_text_color = source.hilited_comment_text_color;
    style.values.hilited_mark_color = source.hilited_mark_color;
    style.values.prevpage_color = source.prevpage_color;
    style.values.nextpage_color = source.nextpage_color;
    if [
        source.font_point,
        source.label_font_point,
        source.comment_font_point,
        source.candidate_abbreviate_length,
        source.baseline,
        source.linespacing,
        source.min_width,
        source.max_width,
        source.min_height,
        source.max_height,
        source.border,
        source.margin_x,
        source.margin_y,
        source.spacing,
        source.candidate_spacing,
        source.hilite_spacing,
        source.hilite_padding_x,
        source.hilite_padding_y,
        source.round_corner,
        source.round_corner_ex,
        source.shadow_radius,
        source.shadow_offset_x,
        source.shadow_offset_y,
    ]
    .into_iter()
    .any(|x| x.abs_diff(0) > 4096)
        || !matches!(source.layout_type, 0..=5)
    {
        return Err("style exceeds native rendering bounds".into());
    }
    style.font_face = utf16(&source.font_face)?;
    style.label_font_face = utf16(&source.label_font_face)?;
    style.comment_font_face = utf16(&source.comment_font_face)?;
    style.label_text_format = utf16(&source.label_text_format)?;
    style.mark_text = utf16(&source.mark_text)?;
    style.current_zhung_icon = utf16(&source.current_zhung_icon)?;
    style.current_ascii_icon = utf16(&source.current_ascii_icon)?;
    style.current_half_icon = utf16(&source.current_half_icon)?;
    style.current_full_icon = utf16(&source.current_full_icon)?;
    if [
        source.font_point,
        source.label_font_point,
        source.comment_font_point,
    ]
    .into_iter()
    .any(|v| v.abs_diff(0) > 256)
    {
        return Err("font size exceeds renderer limit".into());
    }
    style.client_caps = source.client_caps;
    Ok(style)
}
#[cfg(any(feature = "independent-renderer", test))]
pub(crate) fn model(value: &RenderSnapshot) -> Result<(FrameContent, FrameStatus, Style), String> {
    if !value.valid() || value.dpi > 768 {
        return Err("invalid render snapshot".into());
    }
    let source = value.content.as_ref().ok_or("missing content")?;
    if source.candidates.len() > 100 || source.labels.len() > 100 || source.comments.len() > 100 {
        return Err("candidate list exceeds native layout limit".into());
    }
    if source
        .preedit
        .iter()
        .chain(&source.auxiliary)
        .chain(&source.candidates)
        .chain(&source.labels)
        .chain(&source.comments)
        .map(|t| t.units.len())
        .sum::<usize>()
        > 16384
    {
        return Err("candidate text exceeds total rendering limit".into());
    }
    let content = FrameContent {
        preedit: text(source.preedit.as_ref())?,
        auxiliary: text(source.auxiliary.as_ref())?,
        current_page: source.current_page,
        total_pages: source.total_pages,
        highlighted: source.highlighted,
        last_page: source.last_page,
        candidates: source
            .candidates
            .iter()
            .map(|x| text(Some(x)))
            .collect::<Result<_, _>>()?,
        labels: source
            .labels
            .iter()
            .map(|x| text(Some(x)))
            .collect::<Result<_, _>>()?,
        comments: source
            .comments
            .iter()
            .map(|x| text(Some(x)))
            .collect::<Result<_, _>>()?,
    };
    let s = value.status.as_ref().ok_or("missing status")?;
    let status = FrameStatus {
        schema_id: utf16(&s.schema_id)?,
        schema_name: utf16(&s.schema_name)?,
        ascii_mode: s.ascii_mode,
        composing: s.composing,
        disabled: s.disabled,
        full_shape: s.full_shape,
        icon_type: s.icon_type,
    };
    Ok((
        content,
        status,
        convert_style(value.style.as_ref().ok_or("missing style")?)?,
    ))
}

pub struct SnapshotInput<'a> {
    pub id: wire::FrameId,
    pub content: &'a FrameContent,
    pub status: &'a FrameStatus,
    pub style: &'a Style,
    pub anchor: Rect,
    pub work_area: Rect,
    pub dpi: u32,
    pub pointer: Option<PointerPoint>,
    pub reversed: bool,
}
fn encode_text(t: &FrameText) -> wire::Text {
    wire::Text {
        units: wire::utf16le(&t.text),
        attributes: t
            .attributes
            .iter()
            .map(|a| wire::Attribute {
                start: a.range.start,
                end: a.range.end,
                cursor: a.range.cursor,
                kind: a.kind,
            })
            .collect(),
    }
}
fn encode_rect(r: Rect) -> wire::Rect {
    wire::Rect {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}
/// Used by the future TSF presenter: the request contains no native pointer,
/// HWND or borrowed font resource.
pub fn encode_snapshot(input: SnapshotInput<'_>) -> Result<RenderSnapshot, String> {
    let c = input.content;
    let s = input.status;
    let style = input.style;
    let snapshot = RenderSnapshot {
        id: Some(input.id),
        content: Some(wire::Content {
            preedit: Some(encode_text(&c.preedit)),
            auxiliary: Some(encode_text(&c.auxiliary)),
            current_page: c.current_page,
            total_pages: c.total_pages,
            highlighted: c.highlighted,
            last_page: c.last_page,
            candidates: c.candidates.iter().map(encode_text).collect(),
            labels: c.labels.iter().map(encode_text).collect(),
            comments: c.comments.iter().map(encode_text).collect(),
        }),
        status: Some(wire::Status {
            schema_id: wire::utf16le(&s.schema_id),
            schema_name: wire::utf16le(&s.schema_name),
            ascii_mode: s.ascii_mode,
            composing: s.composing,
            disabled: s.disabled,
            full_shape: s.full_shape,
            icon_type: s.icon_type,
        }),
        style: Some(StyleSnapshot {
            font_point: style.values.font_point,
            label_font_point: style.values.label_font_point,
            comment_font_point: style.values.comment_font_point,
            candidate_abbreviate_length: style.values.candidate_abbreviate_length,
            baseline: style.values.baseline,
            linespacing: style.values.linespacing,
            min_width: style.values.min_width,
            max_width: style.values.max_width,
            min_height: style.values.min_height,
            max_height: style.values.max_height,
            border: style.values.border,
            margin_x: style.values.margin_x,
            margin_y: style.values.margin_y,
            spacing: style.values.spacing,
            candidate_spacing: style.values.candidate_spacing,
            hilite_spacing: style.values.hilite_spacing,
            hilite_padding_x: style.values.hilite_padding_x,
            hilite_padding_y: style.values.hilite_padding_y,
            round_corner: style.values.round_corner,
            round_corner_ex: style.values.round_corner_ex,
            shadow_radius: style.values.shadow_radius,
            shadow_offset_x: style.values.shadow_offset_x,
            shadow_offset_y: style.values.shadow_offset_y,
            inline_preedit: style.values.inline_preedit,
            display_tray_icon: style.values.display_tray_icon,
            ascii_tip_follow_cursor: style.values.ascii_tip_follow_cursor,
            paging_on_scroll: style.values.paging_on_scroll,
            enhanced_position: style.values.enhanced_position,
            click_to_capture: style.values.click_to_capture,
            vertical_text_left_to_right: style.values.vertical_text_left_to_right,
            vertical_text_with_wrap: style.values.vertical_text_with_wrap,
            vertical_right_to_left: style.values.vertical_right_to_left,
            vertical_auto_reverse: style.values.vertical_auto_reverse,
            reserve_mark_space: style.values.reserve_mark_space,
            layout_type: style.values.layout_type,
            align_type: style.values.align_type,
            hover_type: style.values.hover_type,
            antialias_mode: style.values.antialias_mode,
            preedit_type: style.values.preedit_type,
            text_color: style.values.text_color,
            candidate_text_color: style.values.candidate_text_color,
            candidate_back_color: style.values.candidate_back_color,
            candidate_shadow_color: style.values.candidate_shadow_color,
            candidate_border_color: style.values.candidate_border_color,
            label_text_color: style.values.label_text_color,
            comment_text_color: style.values.comment_text_color,
            back_color: style.values.back_color,
            shadow_color: style.values.shadow_color,
            border_color: style.values.border_color,
            hilited_text_color: style.values.hilited_text_color,
            hilited_back_color: style.values.hilited_back_color,
            hilited_shadow_color: style.values.hilited_shadow_color,
            hilited_candidate_text_color: style.values.hilited_candidate_text_color,
            hilited_candidate_back_color: style.values.hilited_candidate_back_color,
            hilited_candidate_shadow_color: style.values.hilited_candidate_shadow_color,
            hilited_candidate_border_color: style.values.hilited_candidate_border_color,
            hilited_label_text_color: style.values.hilited_label_text_color,
            hilited_comment_text_color: style.values.hilited_comment_text_color,
            hilited_mark_color: style.values.hilited_mark_color,
            prevpage_color: style.values.prevpage_color,
            nextpage_color: style.values.nextpage_color,
            font_face: wire::utf16le(&style.font_face),
            label_font_face: wire::utf16le(&style.label_font_face),
            comment_font_face: wire::utf16le(&style.comment_font_face),
            label_text_format: wire::utf16le(&style.label_text_format),
            mark_text: wire::utf16le(&style.mark_text),
            current_zhung_icon: wire::utf16le(&style.current_zhung_icon),
            current_ascii_icon: wire::utf16le(&style.current_ascii_icon),
            current_half_icon: wire::utf16le(&style.current_half_icon),
            current_full_icon: wire::utf16le(&style.current_full_icon),
            client_caps: style.client_caps,
        }),
        anchor: Some(encode_rect(input.anchor)),
        work_area: Some(encode_rect(input.work_area)),
        dpi: input.dpi,
        pointer: input.pointer.map(|p| wire::Point { x: p.x, y: p.y }),
        reversed: input.reversed,
        owner_presentation: false,
        bar_scale: 1.0,
        host_layout: None,
        foreground_window: 0,
    };
    if !snapshot.valid() {
        return Err("invalid candidate snapshot".into());
    }
    Ok(snapshot)
}

#[cfg(any(feature = "independent-presenter", test))]
fn encode_corners(c: Corners) -> wire::LayoutCorners {
    wire::LayoutCorners {
        top_left: c.top_left,
        bottom_left: c.bottom_left,
        top_right: c.top_right,
        bottom_right: c.bottom_right,
        hemispherical: c.hemispherical,
    }
}
#[cfg(any(feature = "independent-presenter", test))]
fn encode_text_geometry(t: FrameTextGeometry) -> wire::LayoutTextGeometry {
    wire::LayoutTextGeometry {
        bounds: Some(encode_rect(t.bounds)),
        before: Some(encode_rect(t.before)),
        highlighted: Some(encode_rect(t.highlighted)),
        after: Some(encode_rect(t.after)),
    }
}
#[cfg(any(feature = "independent-presenter", test))]
pub(super) fn encode_layout(layout: &FrameLayout) -> wire::CandidateLayout {
    wire::CandidateLayout {
        width: layout.size.width.max(0) as u32,
        height: layout.size.height.max(0) as u32,
        content: Some(encode_rect(layout.content)),
        highlight: Some(encode_rect(layout.highlight)),
        status_icon: Some(encode_rect(layout.status_icon)),
        previous_page: Some(encode_rect(layout.previous_page)),
        next_page: Some(encode_rect(layout.next_page)),
        preedit: Some(encode_text_geometry(layout.preedit)),
        auxiliary: Some(encode_text_geometry(layout.auxiliary)),
        preedit_range: Some(wire::Attribute {
            start: layout.preedit_range.start,
            end: layout.preedit_range.end,
            cursor: layout.preedit_range.cursor,
            kind: 0,
        }),
        text_rounding: Some(encode_corners(layout.text_rounding)),
        candidates: layout
            .candidates
            .iter()
            .map(|c| wire::LayoutCandidateGeometry {
                bounds: Some(encode_rect(c.bounds)),
                label: Some(encode_rect(c.label)),
                text: Some(encode_rect(c.text)),
                comment: Some(encode_rect(c.comment)),
                rounding: Some(encode_corners(c.rounding)),
            })
            .collect(),
        offset_x: layout.offset_x,
        offset_y: layout.offset_y,
        mark_width: layout.mark_width,
        mark_height: layout.mark_height,
        mark_gap: layout.mark_gap,
        inline_preedit: layout.inline_preedit,
        show_status_icon: layout.show_status_icon,
    }
}
#[cfg(any(feature = "independent-renderer", test))]
fn decode_corners(c: Option<wire::LayoutCorners>) -> Result<Corners, String> {
    let c = c.ok_or("missing layout corners")?;
    Ok(Corners {
        top_left: c.top_left,
        bottom_left: c.bottom_left,
        top_right: c.top_right,
        bottom_right: c.bottom_right,
        hemispherical: c.hemispherical,
    })
}
#[cfg(any(feature = "independent-renderer", test))]
fn decode_geometry(r: Option<wire::Rect>) -> Result<Rect, String> {
    let r = r.ok_or("missing frame geometry")?;
    if [r.left, r.top, r.right, r.bottom]
        .into_iter()
        .any(|v| v.abs_diff(0) > 16384)
    {
        return Err("offscreen geometry exceeds bound".into());
    }
    // Empty/inverted auxiliary rectangles carry the legacy sentinel semantics.
    Ok(rect(r))
}
#[cfg(any(feature = "independent-renderer", test))]
fn decode_text_geometry(t: Option<wire::LayoutTextGeometry>) -> Result<FrameTextGeometry, String> {
    let t = t.ok_or("missing text geometry")?;
    Ok(FrameTextGeometry {
        bounds: decode_geometry(t.bounds)?,
        before: decode_geometry(t.before)?,
        highlighted: decode_geometry(t.highlighted)?,
        after: decode_geometry(t.after)?,
    })
}
#[cfg(any(feature = "independent-renderer", test))]
pub(crate) fn decode_layout(
    layout: &wire::CandidateLayout,
    count: usize,
) -> Result<FrameLayout, String> {
    use weasel_core::candidate::{frame::FrameCandidateGeometry, layout::Extent};
    if !(1..=8192).contains(&layout.width)
        || !(1..=8192).contains(&layout.height)
        || u64::from(layout.width) * u64::from(layout.height) * 4 > wire::MAX_SURFACE_BYTES
        || layout.candidates.len() != count
        || count > 100
        || [
            layout.offset_x,
            layout.offset_y,
            layout.mark_width,
            layout.mark_height,
            layout.mark_gap,
        ]
        .into_iter()
        .any(|x| x.abs_diff(0) > 16384)
    {
        return Err("invalid host frame layout".into());
    }
    let range = layout.preedit_range.ok_or("missing preedit range")?;
    if [range.start, range.end, range.cursor]
        .into_iter()
        .any(|x| x.abs_diff(0) > 16384)
    {
        return Err("invalid preedit range".into());
    }
    Ok(FrameLayout {
        size: Extent {
            width: layout.width as i32,
            height: layout.height as i32,
        },
        content: decode_geometry(layout.content)?,
        highlight: decode_geometry(layout.highlight)?,
        status_icon: decode_geometry(layout.status_icon)?,
        previous_page: decode_geometry(layout.previous_page)?,
        next_page: decode_geometry(layout.next_page)?,
        preedit: decode_text_geometry(layout.preedit)?,
        auxiliary: decode_text_geometry(layout.auxiliary)?,
        preedit_range: FrameRange {
            start: range.start,
            end: range.end,
            cursor: range.cursor,
        },
        text_rounding: decode_corners(layout.text_rounding)?,
        candidates: layout
            .candidates
            .iter()
            .map(|c| {
                Ok(FrameCandidateGeometry {
                    bounds: decode_geometry(c.bounds)?,
                    label: decode_geometry(c.label)?,
                    text: decode_geometry(c.text)?,
                    comment: decode_geometry(c.comment)?,
                    rounding: decode_corners(c.rounding)?,
                })
            })
            .collect::<Result<_, String>>()?,
        offset_x: layout.offset_x,
        offset_y: layout.offset_y,
        mark_width: layout.mark_width,
        mark_height: layout.mark_height,
        mark_gap: layout.mark_gap,
        inline_preedit: layout.inline_preedit,
        show_status_icon: layout.show_status_icon,
    })
}
/// Test-only cross-process foreground selection when the interactive desktop
/// is locked. The production image has no environment/file override.
#[cfg(test)]
pub(crate) fn fixture_foreground_file() -> Option<u64> {
    static PATH: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
    PATH.get_or_init(|| std::env::var_os("WEASEL_TEST_FOREGROUND_FILE").map(Into::into))
        .as_ref()
        .map(|path| {
            std::fs::read_to_string(path)
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(0)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn host_layout_preserves_geometry_and_rejects_invalid_sizes() {
        use weasel_core::candidate::{frame::FrameCandidateGeometry, layout::Extent};
        let layout = FrameLayout {
            size: Extent {
                width: 240,
                height: 64,
            },
            candidates: vec![FrameCandidateGeometry {
                bounds: Rect {
                    left: 5,
                    top: 10,
                    right: 200,
                    bottom: 54,
                },
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut wire = encode_layout(&layout);
        assert_eq!(decode_layout(&wire, 1).unwrap(), layout);
        assert!(decode_layout(&wire, 0).is_err());
        wire.width = 8193;
        assert!(decode_layout(&wire, 1).is_err());
    }
    #[test]
    fn core_wire_core_roundtrip_preserves_style_and_raw_utf16() {
        let mut style = Style::default();
        style.values.font_point = 14;
        style.values.hilited_candidate_back_color = 0x80123456;
        style.values.margin_x = -5;
        style.font_face = vec![0x4e2d, 0xd800];
        let fonts = format!("{}Microsoft YaHei", "Segoe UI Emoji:2600:2600,".repeat(180));
        style.comment_font_face = fonts.encode_utf16().collect();
        style.label_font_face = fonts.encode_utf16().collect();
        let content = FrameContent {
            preedit: FrameText {
                text: vec![0xd800, 0x4e2d],
                attributes: vec![FrameAttribute {
                    range: FrameRange {
                        start: 0,
                        end: 1,
                        cursor: -1,
                    },
                    kind: 1,
                }],
            },
            candidates: vec![FrameText {
                text: vec![0xd83d, 0xdcda],
                attributes: vec![],
            }],
            ..Default::default()
        };
        let status = FrameStatus {
            composing: true,
            schema_id: vec![0x4e2d],
            ..Default::default()
        };
        let id = wire::FrameId {
            stream: Some(wire::StreamId {
                session: 1,
                connection_epoch: 1,
                context_generation: 1,
                window_generation: 1,
                surface_generation: 1,
            }),
            revision: 2,
            input_revision: 1,
        };
        let encoded = encode_snapshot(SnapshotInput {
            id,
            content: &content,
            status: &status,
            style: &style,
            anchor: Rect::default(),
            work_area: Rect {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            },
            dpi: 144,
            pointer: None,
            reversed: false,
        })
        .unwrap();
        let (actual_c, actual_status, actual_style) = model(&encoded).unwrap();
        assert_eq!(actual_c, content);
        assert_eq!(actual_status, status);
        assert_eq!(actual_style, style);
    }
}
