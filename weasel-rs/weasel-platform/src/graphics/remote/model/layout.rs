//! Candidate layout geometry projection.
use super::*;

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
pub(in crate::graphics::remote) fn encode_layout(layout: &FrameLayout) -> wire::CandidateLayout {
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
