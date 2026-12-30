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
