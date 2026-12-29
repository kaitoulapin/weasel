#![forbid(unsafe_code)]
//! Ordered candidate-window drawing primitives, independent of graphics APIs.
//! Text retains UTF-16 until the backend shapes it; labels are expanded here
//! with the same bounded formatter as the layout adapter. No native handles.

pub use crate::ffi::layout_bridge::generated::{
    DrawCommand, DrawKind, IconRole, RenderScene, TextDirection, TextRole,
};
use crate::{
    candidate::frame::{CandidateFrame, FrameTextGeometry},
    candidate::layout::Rect,
    ffi::layout_bridge::generated::Corners,
};

const ALPHA_MASK: u32 = 0xff00_0000;
const MARK_MAX_FRACTION: f64 = 0.618;
const SCHEMA_ICON: i32 = 0;
const HORIZONTAL: i32 = 1;
const VERTICAL_TEXT: i32 = 2;
const HORIZONTAL_FULLSCREEN: i32 = 4;
const VERTICAL_TEXT_FULLSCREEN: i32 = 5;
const ALL_CORNERS: Corners = Corners {
    top_left: true,
    bottom_left: true,
    top_right: true,
    bottom_right: true,
    hemispherical: false,
};

fn visible(color: u32) -> bool {
    color & ALPHA_MASK != 0
}

fn half_alpha(color: u32) -> u32 {
    ((color & ALPHA_MASK) >> 1) & ALPHA_MASK | (color & !ALPHA_MASK)
}

fn width(rect: Rect) -> i32 {
    rect.right - rect.left
}

fn height(rect: Rect) -> i32 {
    rect.bottom - rect.top
}

fn offset(mut rect: Rect, y: i32) -> Rect {
    rect.translate(0, y);
    rect
}

fn inflate(rect: Rect, x: i32, y: i32) -> Rect {
    Rect {
        left: rect.left - x,
        top: rect.top - y,
        right: rect.right + x,
        bottom: rect.bottom + y,
    }
}

#[derive(Clone, Copy)]
struct Highlight {
    radius: i32,
    border: i32,
    fill: u32,
    shadow: u32,
    stroke: u32,
    corners: Corners,
}

struct SceneBuilder<'a> {
    frame: &'a CandidateFrame,
    reversed: bool,
    scene: RenderScene,
}

impl SceneBuilder<'_> {
    fn scale(&self, value: i32) -> i32 {
        (value as f32 * self.frame.dpi_scale()) as i32
    }

    fn layer(&mut self, rect: Rect, style: Highlight) {
        let s = &self.frame.style().values;
        let radius = if style.corners.hemispherical {
            self.scale(s.round_corner_ex) as f32 - self.scale(style.border) as f32 / 2.0
        } else {
            style.radius as f32
        }
        .max(0.0);
        let draw_shadow = visible(style.shadow) && self.scale(s.shadow_radius) != 0;
        let mut push = |kind, color, radius, stroke_width| {
            self.scene.commands.push(DrawCommand {
                kind,
                rect,
                color,
                radius,
                stroke_width,
                corners: style.corners,
                ..DrawCommand::default()
            });
        };
        if draw_shadow {
            push(DrawKind::Shadow, style.shadow, radius, 0);
        }
        if visible(style.fill) {
            push(DrawKind::Fill, style.fill, radius, 0);
        }
        if visible(style.stroke) && style.border != 0 {
            push(
                DrawKind::Stroke,
                style.stroke,
                (radius - style.border as f32 / 2.0).max(0.0),
                style.border,
            );
        }
    }

    fn text(&mut self, rect: Rect, text: &[u16], color: u32, role: TextRole) {
        self.scene.commands.push(DrawCommand {
            kind: DrawKind::Text,
            rect,
            color,
            text: text.to_vec(),
            text_role: role,
            ..DrawCommand::default()
        });
    }

    fn preedit(&mut self, text: &[u16], geometry: FrameTextGeometry, y: i32) {
        let layout = self.frame.layout();
        let s = &self.frame.style().values;
        let range = layout.preedit_range;
        let geometry = FrameTextGeometry {
            bounds: offset(geometry.bounds, y),
            before: offset(geometry.before, y),
            highlighted: offset(geometry.highlighted, y),
            after: offset(geometry.after, y),
        };
        // Preserve the previous painter's shared preedit range for auxiliary text.
        let split = usize::try_from(range.start)
            .ok()
            .zip(usize::try_from(range.end).ok())
            .filter(|&(start, end)| start < end && end <= text.len());
        if let Some((start, end)) = split {
            if start > 0 && geometry.before != Rect::default() {
                self.text(
                    geometry.before,
                    &text[..start],
                    s.text_color,
                    TextRole::Preedit,
                );
            }
            if geometry.highlighted != Rect::default() {
                let rect = geometry.highlighted;
                self.layer(
                    inflate(
                        rect,
                        self.scale(s.hilite_padding_x),
                        self.scale(s.hilite_padding_y),
                    ),
                    Highlight {
                        radius: self.scale(s.round_corner),
                        border: self.scale(s.border),
                        fill: s.hilited_back_color,
                        shadow: s.hilited_shadow_color,
                        stroke: 0,
                        corners: layout.text_rounding,
                    },
                );
                self.text(
                    rect,
                    &text[start..end],
                    s.hilited_text_color,
                    TextRole::Preedit,
                );
            }
            if end < text.len() && geometry.after != Rect::default() {
                self.text(
                    geometry.after,
                    &text[end..],
                    s.text_color,
                    TextRole::Preedit,
                );
            }
        } else {
            self.text(geometry.bounds, text, s.text_color, TextRole::Preedit);
        }

        let content = self.frame.content();
        let presentation = self.frame.presentation(self.reversed);
        if !layout.candidates.is_empty()
            && !s.inline_preedit
            && visible(s.prevpage_color)
            && visible(s.nextpage_color)
        {
            self.text(
                presentation.previous_page,
                &[u16::from(b'<')],
                if content.current_page != 0 {
                    s.prevpage_color
                } else {
                    s.text_color
                },
                TextRole::Preedit,
            );
            self.text(
                presentation.next_page,
                &[u16::from(b'>')],
                if content.last_page {
                    s.text_color
                } else {
                    s.nextpage_color
                },
                TextRole::Preedit,
            );
        }
    }

    fn candidate_layer(&mut self, i: usize, fill: u32, shadow: u32, stroke: u32, border: i32) {
        let layout = self.frame.layout();
        self.layer(
            self.frame.presentation(self.reversed).hits[i],
            Highlight {
                radius: self.scale(self.frame.style().values.round_corner),
                border: self.scale(border),
                fill,
                shadow,
                stroke,
                corners: layout.candidates[i].rounding,
            },
        );
    }

    fn candidates(&mut self, hover: Option<usize>, bar_scale: f32, highlighted_override: i32) {
        let layout = self.frame.layout();
        let s = &self.frame.style().values;
        let content = self.frame.content();
        let presentation = self.frame.presentation(self.reversed);
        let count = layout.candidates.len();
        let highlighted = usize::try_from(highlighted_override)
            .ok()
            .filter(|&i| i < count)
            .or_else(|| {
                usize::try_from(content.highlighted)
                    .ok()
                    .filter(|&i| i < count)
            });
        let hover = if highlighted_override >= 0 {
            None
        } else {
            hover
        };
        for i in 0..count {
            if Some(i) != hover {
                let shadow = if Some(i) == highlighted {
                    s.hilited_candidate_shadow_color
                } else {
                    s.candidate_shadow_color
                };
                self.candidate_layer(i, 0, shadow, 0, 0);
            }
        }
        if let Some(i) = hover.filter(|&i| i < count) {
            self.candidate_layer(
                i,
                half_alpha(s.hilited_candidate_back_color),
                half_alpha(s.hilited_candidate_shadow_color),
                half_alpha(s.hilited_candidate_border_color),
                0,
            );
        }
        for (i, geometry) in layout.candidates.iter().enumerate() {
            let hi = Some(i) == highlighted;
            let choose = |normal, selected| if hi { selected } else { normal };
            self.candidate_layer(
                i,
                choose(s.candidate_back_color, s.hilited_candidate_back_color),
                0,
                choose(s.candidate_border_color, s.hilited_candidate_border_color),
                s.border,
            );
            let y = presentation.candidates[i];
            for (text, rect, color, role) in [
                (
                    content.labels.get(i),
                    geometry.label,
                    choose(s.label_text_color, s.hilited_label_text_color),
                    TextRole::Label,
                ),
                (
                    content.candidates.get(i),
                    geometry.text,
                    choose(s.candidate_text_color, s.hilited_candidate_text_color),
                    TextRole::Candidate,
                ),
                (
                    content.comments.get(i),
                    geometry.comment,
                    choose(s.comment_text_color, s.hilited_comment_text_color),
                    TextRole::Comment,
                ),
            ] {
                if let Some(text) = text
                    && visible(color)
                    && rect != Rect::default()
                    && (role == TextRole::Label || !text.text.is_empty())
                {
                    // An empty source label may still format to nonempty text.
                    if role == TextRole::Label {
                        let label = crate::candidate::label::format_candidate_label(
                            &text.text,
                            &self.frame.style().label_text_format,
                        );
                        if !label.is_empty() {
                            self.text(offset(rect, y), &label, color, role);
                        }
                    } else {
                        self.text(offset(rect, y), &text.text, color, role);
                    }
                }
            }
        }
        if visible(s.hilited_mark_color)
            && let Some(i) = highlighted
        {
            self.mark(presentation.hits[i], bar_scale);
        }
    }

    fn mark(&mut self, rect: Rect, bar_scale: f32) {
        let layout = self.frame.layout();
        let style = self.frame.style();
        let s = &style.values;
        let vertical = matches!(s.layout_type, VERTICAL_TEXT | VERTICAL_TEXT_FULLSCREEN);
        let padx = self.scale(s.hilite_padding_x);
        let pady = self.scale(s.hilite_padding_y);
        if !style.mark_text.is_empty() {
            let vgap = if layout.mark_height != 0 {
                (height(rect) - layout.mark_height) / 2
            } else {
                0
            };
            let hgap = if layout.mark_width != 0 {
                (width(rect) - layout.mark_width) / 2
            } else {
                0
            };
            let mark = if vertical {
                Rect {
                    left: rect.left + hgap,
                    top: rect.top + pady,
                    right: rect.left + hgap + layout.mark_width,
                    bottom: rect.top + pady + layout.mark_height,
                }
            } else {
                Rect {
                    left: rect.left + padx,
                    top: rect.top + vgap,
                    right: rect.left + padx + layout.mark_width,
                    bottom: rect.bottom - vgap,
                }
            };
            self.text(
                mark,
                &style.mark_text,
                s.hilited_mark_color,
                TextRole::Candidate,
            );
        } else {
            let corner = self.scale(s.round_corner);
            let w = (width(rect) - 2 * padx)
                .min(width(rect) - 2 * corner)
                .min((f64::from(width(rect)) * MARK_MAX_FRACTION) as i32);
            let h = (height(rect) - 2 * pady)
                .min(height(rect) - 2 * corner)
                .min((f64::from(height(rect)) * MARK_MAX_FRACTION) as i32);
            let (w, h) = if bar_scale == 1.0 {
                (w, h)
            } else {
                ((w as f32 * bar_scale) as i32, (h as f32 * bar_scale) as i32)
            };
            let (mark, radius) = if vertical {
                let x = rect.left + (width(rect) - w) / 2;
                (
                    Rect {
                        left: x,
                        top: rect.top,
                        right: x + w,
                        bottom: rect.top + layout.mark_height,
                    },
                    layout.mark_height / 2,
                )
            } else {
                let y = rect.top + (height(rect) - h) / 2;
                (
                    Rect {
                        left: rect.left,
                        top: y,
                        right: rect.left + layout.mark_width,
                        bottom: y + h,
                    },
                    layout.mark_width / 2,
                )
            };
            self.layer(
                mark,
                Highlight {
                    radius,
                    border: 0,
                    fill: s.hilited_mark_color,
                    shadow: 0,
                    stroke: 0,
                    corners: ALL_CORNERS,
                },
            );
        }
    }
}

impl Default for DrawCommand {
    fn default() -> Self {
        Self {
            kind: DrawKind::Fill,
            rect: Rect::default(),
            color: 0,
            radius: 0.0,
            stroke_width: 0,
            corners: ALL_CORNERS,
            text_role: TextRole::Candidate,
            text: Vec::new(),
            icon: IconRole::Chinese,
        }
    }
}

pub fn build_render_scene(
    frame: &CandidateFrame,
    reversed: bool,
    hover_index: i32,
    bar_scale: f32,
) -> RenderScene {
    build_render_scene_with_highlight(frame, reversed, hover_index, bar_scale, -1)
}

/// A press temporarily projects a full candidate highlight without altering
/// the immutable logical frame or its measured hit geometry.
pub fn build_render_scene_with_highlight(
    frame: &CandidateFrame,
    reversed: bool,
    hover_index: i32,
    bar_scale: f32,
    highlighted_override: i32,
) -> RenderScene {
    let style = frame.style();
    let s = &style.values;
    let direction = match s.layout_type {
        HORIZONTAL | HORIZONTAL_FULLSCREEN => TextDirection::Horizontal,
        VERTICAL_TEXT | VERTICAL_TEXT_FULLSCREEN if s.vertical_text_left_to_right => {
            TextDirection::VerticalLtr
        }
        VERTICAL_TEXT | VERTICAL_TEXT_FULLSCREEN => TextDirection::VerticalRtl,
        _ => TextDirection::HorizontalOverhang,
    };
    let mut b = SceneBuilder {
        frame,
        reversed,
        scene: RenderScene {
            direction,
            commands: Vec::new(),
        },
    };
    if frame.hidden() {
        return b.scene;
    }
    let layout = frame.layout();
    let c = frame.content();
    let p = frame.presentation(reversed);
    let nonempty =
        !c.preedit.text.is_empty() || !c.auxiliary.text.is_empty() || !c.candidates.is_empty();
    if (!s.inline_preedit && nonempty)
        || (s.inline_preedit && (!layout.candidates.is_empty() || !c.auxiliary.text.is_empty()))
    {
        b.layer(
            layout.content,
            Highlight {
                radius: b.scale(s.round_corner_ex),
                border: b.scale(s.border),
                fill: s.back_color,
                shadow: s.shadow_color,
                stroke: s.border_color,
                corners: ALL_CORNERS,
            },
        );
    }
    if !layout.inline_preedit && !c.preedit.text.is_empty() {
        b.preedit(&c.preedit.text, layout.preedit, p.preedit);
    }
    if !c.auxiliary.text.is_empty() {
        b.preedit(&c.auxiliary.text, layout.auxiliary, p.auxiliary);
    }
    if !layout.candidates.is_empty() {
        b.candidates(
            usize::try_from(hover_index).ok(),
            bar_scale,
            highlighted_override,
        );
    }
    if layout.show_status_icon {
        let status = frame.status();
        let icon = if status.disabled {
            IconRole::Disabled
        } else if status.ascii_mode {
            IconRole::Ascii
        } else if status.icon_type == SCHEMA_ICON {
            IconRole::Chinese
        } else if status.full_shape {
            IconRole::Full
        } else {
            IconRole::Half
        };
        b.scene.commands.push(DrawCommand {
            kind: DrawKind::Icon,
            rect: offset(layout.status_icon, p.preedit),
            icon,
            ..DrawCommand::default()
        });
    }
    b.scene
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Style,
        candidate::frame::{
            FrameCandidateGeometry, FrameContent, FrameLayout, FrameRange, FrameStatus, FrameText,
            make_candidate_frame,
        },
    };
    fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        }
    }
    fn sample(style: Style, status: FrameStatus, hidden: bool) -> Box<CandidateFrame> {
        let words = if hidden {
            vec![]
        } else {
            vec![FrameText {
                text: vec![0xd800, 0x4e2d],
                ..Default::default()
            }]
        };
        let count = words.len();
        let content = FrameContent {
            candidates: words,
            labels: vec![FrameText::default()],
            comments: vec![FrameText {
                text: vec![0x61],
                ..Default::default()
            }],
            preedit: FrameText {
                text: vec![0x61, 0xd800, 0x62],
                ..Default::default()
            },
            highlighted: 0,
            ..Default::default()
        };
        let geometry = FrameCandidateGeometry {
            bounds: rect(10, 30, 80, 24),
            label: rect(12, 30, 9, 24),
            text: rect(24, 30, 30, 24),
            comment: rect(55, 30, 30, 24),
            rounding: ALL_CORNERS,
        };
        let layout = FrameLayout {
            content: rect(0, 0, 100, 80),
            candidates: vec![geometry; count],
            preedit: FrameTextGeometry {
                bounds: rect(10, 5, 90, 15),
                before: rect(10, 5, 10, 15),
                highlighted: rect(20, 5, 10, 15),
                after: rect(30, 5, 10, 15),
            },
            preedit_range: FrameRange {
                start: 1,
                end: 2,
                cursor: -1,
            },
            text_rounding: ALL_CORNERS,
            previous_page: rect(60, 5, 15, 15),
            next_page: rect(75, 5, 15, 15),
            status_icon: rect(85, 60, 15, 15),
            show_status_icon: true,
            mark_width: 4,
            mark_height: 15,
            ..Default::default()
        };
        make_candidate_frame(content, status, style, layout, 1, 1.0, false)
    }
    fn style() -> Style {
        let mut style = Style::default();
        let s = &mut style.values;
        s.back_color = 0xff11_2233;
        s.shadow_color = 0x8011_2233;
        s.shadow_radius = 4;
        s.border = 2;
        s.border_color = 0xff00_9999;
        s.round_corner = 4;
        s.round_corner_ex = 8;
        s.hilite_padding_x = 2;
        s.hilite_padding_y = 3;
        s.text_color = 0xff00_0001;
        s.hilited_text_color = 0xff00_0002;
        s.hilited_back_color = 0xff00_0003;
        s.prevpage_color = 0xff00_0004;
        s.nextpage_color = 0xff00_0005;
        s.hilited_candidate_text_color = 0xff00_0006;
        s.hilited_candidate_back_color = 0xff00_0007;
        s.hilited_candidate_shadow_color = 0x8000_0008;
        s.hilited_candidate_border_color = 0xff00_0009;
        s.hilited_label_text_color = 0xff00_000a;
        s.hilited_mark_color = 0xff00_000b;
        style
    }
    #[test]
    fn scene_keeps_layer_order_utf16_and_empty_label_source() {
        let frame = sample(style(), FrameStatus::default(), false);
        let scene = build_render_scene(&frame, false, -1, 1.0);
        let commands = &scene.commands;
        assert_eq!(
            commands[..3].iter().map(|c| c.kind).collect::<Vec<_>>(),
            [DrawKind::Shadow, DrawKind::Fill, DrawKind::Stroke]
        );
        assert_eq!(commands[2].radius, 7.0);
        let texts = commands
            .iter()
            .filter(|c| c.kind == DrawKind::Text)
            .collect::<Vec<_>>();
        assert_eq!(texts[1].text, [0xd800]);
        assert_eq!(texts[1].color, 0xff00_0002);
        assert_eq!(texts[3].text, [u16::from(b'<')]);
        assert_eq!(texts[3].color, frame.style().values.text_color);
        assert_eq!(texts[4].text, [u16::from(b'>')]);
        assert_eq!(texts[4].color, frame.style().values.nextpage_color);
        assert_eq!(texts[5].text_role, TextRole::Label);
        assert_eq!(texts[5].text, [u16::from(b'.')]);
        assert_eq!(texts[6].text, [0xd800, 0x4e2d]);
        assert_eq!(texts.len(), 7); // transparent comment omitted
        assert_eq!(commands.last().unwrap().kind, DrawKind::Icon);
    }
    #[test]
    fn highlight_radius_preserves_fractional_values_and_clamps_negative_values() {
        let bounds = rect(0, 0, 30, 20);
        for (round_corner_ex, border, hemispherical, expected) in [
            (8, 3, true, [6.5, 6.5, 5.0]),
            (1, 3, true, [0.0, 0.0, 0.0]),
            (0, 3, false, [0.0, 0.0, 0.0]),
            (0, 3, true, [0.0, 0.0, 0.0]),
            (1, 3, false, [1.0, 1.0, 0.0]),
        ] {
            let mut style = style();
            style.values.round_corner_ex = round_corner_ex;
            let frame = sample(style, FrameStatus::default(), false);
            let mut builder = SceneBuilder {
                frame: &frame,
                reversed: false,
                scene: RenderScene {
                    direction: TextDirection::Horizontal,
                    commands: Vec::new(),
                },
            };
            builder.layer(
                bounds,
                Highlight {
                    radius: round_corner_ex,
                    border,
                    fill: 0xff00_0001,
                    shadow: 0xff00_0002,
                    stroke: 0xff00_0003,
                    corners: Corners {
                        hemispherical,
                        ..ALL_CORNERS
                    },
                },
            );
            let commands = &builder.scene.commands;
            assert_eq!(
                commands.iter().map(|c| c.kind).collect::<Vec<_>>(),
                [DrawKind::Shadow, DrawKind::Fill, DrawKind::Stroke]
            );
            assert_eq!(
                commands.iter().map(|c| c.radius).collect::<Vec<_>>(),
                expected
            );
        }
    }

    #[test]
    fn hover_half_alpha_and_mark_follow_reversed_hit_geometry() {
        let frame = sample(style(), FrameStatus::default(), false);
        let scene = build_render_scene(&frame, true, 0, 0.7);
        let hit = frame.presentation(true).hits[0];
        assert!(
            scene
                .commands
                .iter()
                .any(|c| c.kind == DrawKind::Fill && c.rect == hit && c.color == 0x7f00_0007)
        );
        assert!(
            scene
                .commands
                .iter()
                .any(|c| c.kind == DrawKind::Shadow && c.rect == hit && c.color == 0x4000_0008)
        );
        assert!(
            !scene
                .commands
                .iter()
                .any(|c| c.kind == DrawKind::Shadow && c.rect == hit && c.color == 0x8000_0008)
        );
        let mark = scene
            .commands
            .iter()
            .find(|c| c.color == 0xff00_000b)
            .unwrap();
        assert_eq!(mark.rect.left, hit.left);
        assert_eq!(width(mark.rect), 4);
        assert!(height(mark.rect) < height(hit));
    }
    #[test]
    fn press_projects_full_highlight_and_shrinks_marker_without_changing_model() {
        let original = sample(style(), FrameStatus::default(), false);
        let mut content = original.content().clone();
        content.candidates.push(FrameText {
            text: vec![0x4e8c],
            ..Default::default()
        });
        content.labels.push(FrameText::default());
        content.comments.push(FrameText::default());
        let mut layout = original.layout().clone();
        let mut geometry = layout.candidates[0];
        geometry.bounds = rect(10, 56, 80, 24);
        geometry.label = rect(12, 56, 9, 24);
        geometry.text = rect(24, 56, 30, 24);
        geometry.comment = rect(55, 56, 30, 24);
        layout.candidates.push(geometry);
        let frame = make_candidate_frame(
            content,
            original.status().clone(),
            original.style().clone(),
            layout,
            2,
            1.0,
            false,
        );
        let actual = frame.content().highlighted;
        let normal = build_render_scene(&frame, false, -1, 1.0);
        let base = build_render_scene_with_highlight(&frame, false, -1, 1.0, 1);
        let pressed = build_render_scene_with_highlight(&frame, false, -1, 0.8, 1);
        let hit = frame.presentation(false).hits[1];
        assert!(
            pressed
                .commands
                .iter()
                .any(|c| c.kind == DrawKind::Fill && c.rect == hit && c.color == 0xff00_0007)
        );
        let marker = |scene: &RenderScene| {
            scene
                .commands
                .iter()
                .find(|c| c.color == 0xff00_000b)
                .unwrap()
                .rect
        };
        assert!(height(marker(&pressed)) < height(marker(&base)));
        assert_eq!(marker(&pressed).left, hit.left);
        assert!(marker(&pressed).top >= hit.top && marker(&pressed).bottom <= hit.bottom);
        assert!(marker(&normal).top < marker(&pressed).top);
        assert_eq!(frame.content().highlighted, actual);
    }

    #[test]
    fn icon_priority_and_vertical_direction() {
        for (status, role) in [
            (
                FrameStatus {
                    disabled: true,
                    ascii_mode: true,
                    ..Default::default()
                },
                IconRole::Disabled,
            ),
            (
                FrameStatus {
                    ascii_mode: true,
                    ..Default::default()
                },
                IconRole::Ascii,
            ),
            (FrameStatus::default(), IconRole::Chinese),
            (
                FrameStatus {
                    icon_type: 1,
                    full_shape: true,
                    ..Default::default()
                },
                IconRole::Full,
            ),
            (
                FrameStatus {
                    icon_type: 1,
                    ..Default::default()
                },
                IconRole::Half,
            ),
        ] {
            let mut theme = style();
            theme.values.layout_type = VERTICAL_TEXT_FULLSCREEN;
            theme.values.vertical_text_left_to_right = true;
            let frame = sample(theme, status, false);
            let scene = build_render_scene(&frame, false, 99, 1.0);
            assert_eq!(scene.direction, TextDirection::VerticalLtr);
            assert_eq!(scene.commands.last().unwrap().icon, role);
        }
    }
    #[test]
    fn hidden_scene_has_no_primitives() {
        let mut theme = style();
        theme.values.inline_preedit = true;
        let frame = sample(theme, FrameStatus::default(), true);
        assert!(frame.hidden());
        assert!(
            build_render_scene(&frame, false, 0, 1.0)
                .commands
                .is_empty()
        );
    }
}
