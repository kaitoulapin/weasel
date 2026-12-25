//! DirectWrite measurement implementation of the safe render trait. Every
//! live format is kept by a COM RAII owner, even if the LRU evicts its entry.
use super::{TextGraphics, measure};
use crate::graphics::{
    bridge::{ActiveFontHandles, FontSettings, LayoutSettings, TextMeasureSettings},
    draw::path,
    raw,
};
use weasel_core::{
    Style,
    candidate::chrome::FontSizes,
    candidate::frame::{FrameContent, FrameLayout, FrameStatus},
    candidate::layout::{Extent, LineMetrics, Rect},
    candidate::path::Corners,
};
use weasel_render::{LayoutMetrics, MeasureRole};
use windows::{
    Win32::Graphics::{Direct2D::ID2D1Factory2, DirectWrite::*},
    core::Interface,
};
use windows_numerics::Vector2;

pub(super) struct ColumnCache {
    format: IDWriteTextFormat1,
    max_width: i32,
    width: i32,
}
const SAMPLES: &[&[u16]] = &[
    &[0x4e2d],
    &[0x3042],
    &[0xd55c],
    &[0xff37],
    &[0xd83d, 0xdcd6],
    &[0xd83d, 0xdcda],
    &[0xd83d, 0xde00],
    &[0xd83d, 0xde80],
];
const ROUND: Corners = Corners {
    top_left: true,
    bottom_left: true,
    top_right: true,
    bottom_right: true,
    hemispherical: false,
};
fn role_index(role: MeasureRole) -> usize {
    match role {
        MeasureRole::Preedit => 0,
        MeasureRole::Candidate | MeasureRole::Mark => 1,
        MeasureRole::Label => 2,
        MeasureRole::Comment => 3,
    }
}
fn vertical(style: &Style) -> bool {
    matches!(style.values.layout_type, 2 | 5)
}
fn automatic(style: &Style) -> bool {
    (style.values.linespacing == 0 || style.values.baseline == 0)
        && matches!(style.values.layout_type, 0 | 1 | 3 | 4)
}
fn measure_settings(style: &Style) -> TextMeasureSettings {
    let v = &style.values;
    TextMeasureSettings {
        max_width: v.max_width,
        max_height: v.max_height,
        horizontal: matches!(v.layout_type, 1 | 4),
        vertical: vertical(style),
        left_to_right: v.vertical_text_left_to_right,
        automatic: automatic(style),
    }
}
impl TextGraphics {
    pub fn configure_fonts(
        &mut self,
        font_style: &Style,
        device_style: &Style,
        points: FontSizes,
        dpi_font: f32,
    ) {
        let v = &device_style.values;
        let vertical = vertical(device_style);
        let settings = FontSettings {
            dpi_scale: dpi_font,
            linespacing: v.linespacing,
            baseline: v.baseline,
            vertical,
            left_to_right: v.vertical_text_left_to_right,
            automatic: automatic(device_style),
        };
        let no_wrap = (!vertical && v.max_width == 0) || (vertical && v.max_height == 0);
        let wrap = if no_wrap {
            DWRITE_WORD_WRAPPING_NO_WRAP
        } else {
            DWRITE_WORD_WRAPPING_WHOLE_WORD
        };
        let preedit_wrap = if no_wrap {
            DWRITE_WORD_WRAPPING_NO_WRAP
        } else {
            DWRITE_WORD_WRAPPING_CHARACTER
        };
        let acquire =
            |graphics: &mut TextGraphics, face: &[u16], point, wrap: DWRITE_WORD_WRAPPING| {
                graphics.get_or_create_format(face, point, wrap.0, &settings)
            };
        let preedit = acquire(self, &font_style.font_face, points.candidate, preedit_wrap);
        let candidate = acquire(self, &font_style.font_face, points.candidate, wrap);
        let label = acquire(self, &font_style.label_font_face, points.label, wrap);
        let comment = acquire(self, &font_style.comment_font_face, points.comment, wrap);
        self.active = [preedit, candidate, label, comment];
    }
    pub fn active_handles(&self) -> ActiveFontHandles {
        let address = |i: usize| self.active[i].as_ref().map_or(0, raw);
        ActiveFontHandles {
            preedit: address(0),
            candidate: address(1),
            label: address(2),
            comment: address(3),
        }
    }
    fn measured(
        &self,
        format: &IDWriteTextFormat1,
        text: &[u16],
        settings: &TextMeasureSettings,
    ) -> Extent {
        self.factory
            .as_ref()
            .and_then(|factory| measure(factory, format, text, settings).ok())
            .map_or(Extent::default(), |(width, height)| Extent {
                width,
                height,
            })
    }
    fn floor(
        &mut self,
        format: &IDWriteTextFormat1,
        comment: bool,
        settings: &TextMeasureSettings,
    ) -> i32 {
        if self.factory.is_none() {
            return 0;
        }
        let index = usize::from(comment);
        if let Some(cache) = &self.column_cache[index]
            && cache.format == *format
            && cache.max_width == settings.max_width
        {
            return cache.width;
        }
        let mut width = SAMPLES
            .iter()
            .map(|sample| self.measured(format, sample, settings).width)
            .max()
            .unwrap_or(0);
        if settings.max_width > 0 {
            width = width.min(settings.max_width);
        }
        self.column_cache[index] = Some(ColumnCache {
            format: format.clone(),
            max_width: settings.max_width,
            width,
        });
        width
    }
    /// # Safety
    /// The native projection, if nonzero, borrows a live format on this thread.
    pub unsafe fn column_floor(
        &mut self,
        address: usize,
        comment: bool,
        settings: &TextMeasureSettings,
    ) -> i32 {
        let ptr = address as *mut std::ffi::c_void;
        // SAFETY: the native projection is kept alive for the call.
        unsafe { IDWriteTextFormat1::from_raw_borrowed(&ptr) }
            .map_or(0, |format| self.floor(format, comment, settings))
    }
    /// # Safety
    /// A nonzero shape factory address borrows a live ID2D1Factory2 on this UI
    /// thread. Everything else is an ordinary Rust borrow or an owned value.
    pub unsafe fn build_layout(
        &mut self,
        content: &FrameContent,
        status: &FrameStatus,
        style: &Style,
        device_style: &Style,
        settings: &LayoutSettings,
    ) -> FrameLayout {
        let ptr = settings.factory as *mut std::ffi::c_void;
        // SAFETY: the synchronous native caller keeps the factory alive.
        let factory = unsafe { ID2D1Factory2::from_raw_borrowed(&ptr) };
        self.build_layout_owned(content, status, style, device_style, settings, factory)
    }

    pub(in crate::graphics) fn build_layout_owned(
        &mut self,
        content: &FrameContent,
        status: &FrameStatus,
        style: &Style,
        device_style: &Style,
        settings: &LayoutSettings,
        factory: Option<&ID2D1Factory2>,
    ) -> FrameLayout {
        let mut backend = DirectWriteMetrics {
            text: self,
            factory,
            device_style,
            dpi_font: settings.dpi_font,
            dpi_layout: settings.dpi_layout,
            icon_size: settings.icon_size,
        };
        weasel_render::build_layout(content, status, style, settings.work_area, &mut backend)
            .unwrap_or_default()
    }
}
struct DirectWriteMetrics<'a> {
    text: &'a mut TextGraphics,
    factory: Option<&'a ID2D1Factory2>,
    device_style: &'a Style,
    dpi_font: f32,
    dpi_layout: f32,
    icon_size: i32,
}
impl LayoutMetrics for DirectWriteMetrics<'_> {
    fn dpi_scale(&self) -> f32 {
        self.dpi_layout
    }
    fn status_icon_size(&self) -> i32 {
        self.icon_size
    }
    fn measure(&mut self, text: &[u16], role: MeasureRole) -> Extent {
        self.text.active[role_index(role)]
            .as_ref()
            .map_or(Extent::default(), |format| {
                self.text
                    .measured(format, text, &measure_settings(self.device_style))
            })
    }
    fn minimum_column_width(&mut self, role: MeasureRole) -> i32 {
        let Some(format) = self.text.active[role_index(role)].clone() else {
            return 0;
        };
        self.text.floor(
            &format,
            role == MeasureRole::Comment,
            &measure_settings(self.device_style),
        )
    }
    fn line_metrics(&self, role: MeasureRole) -> LineMetrics {
        self.text.active[role_index(role)]
            .as_ref()
            .map_or(LineMetrics::default(), |format| {
                // SAFETY: the format owner remains live on this thread.
                let font_size = unsafe { format.GetFontSize() };
                let line = super::line_metrics(
                    font_size,
                    self.device_style.values.linespacing,
                    self.device_style.values.baseline,
                );
                LineMetrics {
                    height: line.height,
                    baseline: line.baseline,
                }
            })
    }
    fn current_font_points(&self) -> FontSizes {
        let point = |role| {
            self.text.active[role_index(role)]
                .as_ref()
                .map_or(0, |format| {
                    // SAFETY: the format belongs to the current text owner.
                    (unsafe { format.GetFontSize() } / self.dpi_font) as i32
                })
        };
        FontSizes {
            candidate: point(MeasureRole::Candidate),
            label: point(MeasureRole::Label),
            comment: point(MeasureRole::Comment),
        }
    }
    fn resize_fonts(&mut self, style: &Style, points: FontSizes) {
        self.text
            .configure_fonts(style, self.device_style, points, self.dpi_font);
    }
    fn highlight_overflow(
        &mut self,
        background: Rect,
        highlight: Rect,
        background_radius: i32,
        highlight_radius: i32,
    ) -> bool {
        shape_overflow(
            self.factory,
            background,
            highlight,
            background_radius,
            highlight_radius,
        )
    }
}

/// # Safety
/// A nonzero address borrows a live ID2D1Factory2 on the current thread.
pub unsafe fn highlight_overflow(
    address: usize,
    background: Rect,
    highlight: Rect,
    background_radius: i32,
    highlight_radius: i32,
) -> bool {
    let ptr = address as *mut std::ffi::c_void;
    // SAFETY: native caller retains the projected factory throughout the call.
    let factory = unsafe { ID2D1Factory2::from_raw_borrowed(&ptr) };
    shape_overflow(
        factory,
        background,
        highlight,
        background_radius,
        highlight_radius,
    )
}
fn shape_overflow(
    factory: Option<&ID2D1Factory2>,
    background: Rect,
    highlight: Rect,
    background_radius: i32,
    highlight_radius: i32,
) -> bool {
    let Some(factory) = factory else {
        return false;
    };
    let Ok(shape) = path(factory, background, background_radius as f32, ROUND) else {
        return false;
    };
    const ARC_CENTER_INSET: f32 = 0.414_213_57;
    let offset = highlight_radius as f32 * ARC_CENTER_INSET;
    let (l, t, r, b) = (
        highlight.left as f32 + offset,
        highlight.top as f32 + offset,
        highlight.right as f32 - offset,
        highlight.bottom as f32 - offset,
    );
    for point in [
        Vector2 { x: l, y: t },
        Vector2 { x: l, y: b },
        Vector2 { x: r, y: b },
        Vector2 { x: r, y: t },
    ] {
        // SAFETY: shape owns its COM reference. Null transform is identity.
        if !unsafe { shape.FillContainsPoint(point, None, 1.0) }
            .map(|inside| inside.as_bool())
            .unwrap_or(false)
        {
            return true;
        }
    }
    highlight.left <= background.left
        || highlight.right >= background.right
        || highlight.top <= background.top
        || highlight.bottom >= background.bottom
}
