//! DirectWrite font-format cache and text measurement.
//! All persistent COM objects are owned here. The existing native adapter
//! may temporarily borrow a projected COM format during the transition.
use super::{
    SharedGraphics,
    bridge::{
        FontDefinition, FontSettings, LayoutHandle, LineMetrics, TextMeasure, TextMeasureSettings,
    },
    raw,
};
use std::{collections::BTreeMap, marker::PhantomData, rc::Rc};
use weasel_core::candidate::{layout::Rect, scene::TextDirection};
use windows::{
    Win32::{Foundation::E_POINTER, Graphics::DirectWrite::*},
    core::{Error, Interface, PCWSTR, Result, w},
};
use windows_numerics::Vector2;
#[cfg(feature = "vello-base")]
pub(super) mod capture;
mod descriptor;
mod layout_backend;
use layout_backend::ColumnCache;
pub(crate) use layout_backend::highlight_overflow;
const MAX_FORMATS: usize = 32;
struct CachedFormat {
    format: IDWriteTextFormat1,
    last_used: u64,
}
type FontKey = (Vec<u16>, i32, i32);

pub struct TextGraphics {
    factory: Option<IDWriteFactory2>,
    cache: BTreeMap<FontKey, CachedFormat>,
    clock: u64,
    active: [Option<IDWriteTextFormat1>; 4],
    column_cache: [Option<ColumnCache>; 2],
    _thread: PhantomData<Rc<()>>,
}

pub fn new_text_graphics() -> Box<TextGraphics> {
    Box::new(TextGraphics {
        factory: None,
        cache: BTreeMap::new(),
        clock: 0,
        active: Default::default(),
        column_cache: Default::default(),
        _thread: PhantomData,
    })
}

fn automatic_metrics(font_size: f32) -> LineMetrics {
    let height = (font_size * 1.2).ceil() as i32;
    LineMetrics {
        height,
        baseline: (height as f32 * 0.8 + 0.5).floor() as i32,
    }
}

fn apply_format(format: &IDWriteTextFormat1, point: i32, s: &FontSettings) {
    let base: &IDWriteTextFormat = format;
    // SAFETY: format belongs to the current apartment. Preserve the native
    // dynamic style and line spacing update order, including ignored errors.
    unsafe {
        if s.vertical {
            let _ = base.SetFlowDirection(if s.left_to_right {
                DWRITE_FLOW_DIRECTION_LEFT_TO_RIGHT
            } else {
                DWRITE_FLOW_DIRECTION_RIGHT_TO_LEFT
            });
            let _ = base.SetReadingDirection(DWRITE_READING_DIRECTION_TOP_TO_BOTTOM);
        } else {
            let _ = base.SetFlowDirection(DWRITE_FLOW_DIRECTION_TOP_TO_BOTTOM);
            let _ = base.SetReadingDirection(DWRITE_READING_DIRECTION_LEFT_TO_RIGHT);
        }
        let _ = base.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
        let _ = base.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        if s.linespacing != 0 && s.baseline != 0 {
            let spacing = s.dpi_scale * (s.linespacing as f32 / 100.0);
            let baseline = if s.vertical {
                spacing / 2.0
            } else {
                s.dpi_scale * (s.baseline as f32 / 100.0)
            };
            let _ = base.SetLineSpacing(
                DWRITE_LINE_SPACING_METHOD_UNIFORM,
                point as f32 * spacing,
                point as f32 * baseline,
            );
        } else if s.automatic {
            let metrics = automatic_metrics(base.GetFontSize());
            let _ = base.SetLineSpacing(
                DWRITE_LINE_SPACING_METHOD_UNIFORM,
                metrics.height as f32,
                metrics.baseline as f32,
            );
        } else {
            let _ = base.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_DEFAULT, 0.0, 0.0);
        }
    }
}

fn create_format(
    factory: &IDWriteFactory2,
    point: i32,
    wrap: i32,
    settings: &FontSettings,
    definition: &FontDefinition,
) -> Result<IDWriteTextFormat1> {
    // SAFETY: all passed UTF-16 font names are terminated in owned local
    // buffers and DirectWrite owns the created fallback/format references.
    unsafe {
        let base: &IDWriteFactory = factory;
        let format = base.CreateTextFormat(
            w!("_InvalidFontName_"),
            None::<&IDWriteFontCollection>,
            DWRITE_FONT_WEIGHT(definition.weight),
            DWRITE_FONT_STYLE(definition.style),
            DWRITE_FONT_STRETCH(definition.stretch),
            point as f32 * settings.dpi_scale,
            w!(""),
        )?;
        let format = format.cast::<IDWriteTextFormat1>()?;
        let _ = format.SetWordWrapping(DWRITE_WORD_WRAPPING(wrap));
        if let Ok(builder) = factory.CreateFontFallbackBuilder() {
            for mapping in &definition.mappings {
                let mut family = mapping.family.clone();
                family.push(0);
                let range = DWRITE_UNICODE_RANGE {
                    first: mapping.first,
                    last: mapping.last,
                };
                let _ = builder.AddMapping(
                    &[range],
                    &[family.as_ptr()],
                    None::<&IDWriteFontCollection>,
                    PCWSTR::null(),
                    PCWSTR::null(),
                    1.0,
                );
            }
            if let Ok(system) = factory.GetSystemFontFallback() {
                let _ = builder.AddMappings(&system);
            }
            if let Ok(fallback) = builder.CreateFontFallback() {
                let _ = format.SetFontFallback(&fallback);
            }
        }
        apply_format(&format, point, settings);
        Ok(format)
    }
}

impl TextGraphics {
    pub(super) fn factory_ref(&self) -> Option<&IDWriteFactory2> {
        self.factory.as_ref()
    }
    #[cfg(any(feature = "independent-renderer", feature = "native-bridge"))]
    pub(super) fn active_format(&self, index: usize) -> Option<&IDWriteTextFormat1> {
        self.active.get(index).and_then(Option::as_ref)
    }
    pub fn set_factory(&mut self, shared: &SharedGraphics) {
        self.replace_factory(shared.resources.as_ref().map(|s| s.write_factory.clone()));
    }
    pub(super) fn replace_factory(&mut self, next: Option<IDWriteFactory2>) {
        if self.factory.as_ref().map(raw) != next.as_ref().map(raw) {
            // A graphics reset can change the factory without a style or DPI
            // change. Active formats have independent COM references; keep
            // them until the caller explicitly reconfigures or clears them.
            self.cache.clear();
            self.clock = 0;
            self.column_cache = Default::default();
        }
        self.factory = next;
    }
    pub fn clear_cache(&mut self) {
        self.cache.clear();
        self.clock = 0;
        self.active = Default::default();
        self.column_cache = Default::default();
    }
    fn get_or_create_format(
        &mut self,
        face: &[u16],
        point: i32,
        wrap: i32,
        settings: &FontSettings,
    ) -> Option<IDWriteTextFormat1> {
        if face.is_empty() || point <= 0 {
            return None;
        }
        let cached = self.cached_format(face, point, wrap, settings);
        if cached.is_some() {
            cached
        } else {
            let definition = descriptor::parse_font(face);
            self.create_format(face, point, wrap, settings, &definition)
        }
    }
    fn cached_format(
        &mut self,
        face: &[u16],
        point: i32,
        wrap: i32,
        settings: &FontSettings,
    ) -> Option<IDWriteTextFormat1> {
        let key = (face.to_vec(), point, wrap);
        if let Some(entry) = self.cache.get_mut(&key) {
            self.clock = self.clock.wrapping_add(1);
            entry.last_used = self.clock;
            apply_format(&entry.format, point, settings);
            Some(entry.format.clone())
        } else {
            None
        }
    }
    fn create_format(
        &mut self,
        face: &[u16],
        point: i32,
        wrap: i32,
        settings: &FontSettings,
        definition: &FontDefinition,
    ) -> Option<IDWriteTextFormat1> {
        let Some(factory) = &self.factory else {
            return None;
        };
        let Ok(format) = create_format(factory, point, wrap, settings, definition) else {
            return None;
        };
        if self.cache.len() >= MAX_FORMATS
            && let Some(key) = self
                .cache
                .iter()
                .min_by_key(|(_, v)| v.last_used)
                .map(|(k, _)| k.clone())
        {
            self.cache.remove(&key);
        }
        self.clock = self.clock.wrapping_add(1);
        self.cache.insert(
            (face.to_vec(), point, wrap),
            CachedFormat {
                format: format.clone(),
                last_used: self.clock,
            },
        );
        Some(format)
    }

    /// # Safety
    /// The address is a live borrowed IDWriteTextFormat1 on this UI thread.
    pub unsafe fn layout(
        &self,
        address: usize,
        text: &[u16],
        width: f32,
        height: f32,
    ) -> LayoutHandle {
        let ptr = address as *mut std::ffi::c_void;
        // SAFETY: caller keeps the ComPtr alive for this synchronous call.
        let format = unsafe { IDWriteTextFormat1::from_raw_borrowed(&ptr) };
        let result = (|| {
            let factory = self
                .factory
                .as_ref()
                .ok_or_else(|| Error::from_hresult(E_POINTER))?;
            let format = format.ok_or_else(|| Error::from_hresult(E_POINTER))?;
            create_layout(factory, format, text, width, height)
        })();
        match result {
            // Transfer exactly one owned COM reference to the native Attach().
            Ok(layout) => LayoutHandle {
                hr: 0,
                address: layout.into_raw() as usize,
            },
            Err(e) => LayoutHandle {
                hr: e.code().0,
                address: 0,
            },
        }
    }

    /// # Safety
    /// The address is a live borrowed IDWriteTextFormat1 on this UI thread,
    /// or zero to request an empty extent.
    pub unsafe fn measure(
        &self,
        address: usize,
        text: &[u16],
        settings: &TextMeasureSettings,
    ) -> TextMeasure {
        let ptr = address as *mut std::ffi::c_void;
        // SAFETY: native format is borrowed only until this call returns.
        let Some(format) = (unsafe { IDWriteTextFormat1::from_raw_borrowed(&ptr) }) else {
            return TextMeasure::default();
        };
        let Some(factory) = &self.factory else {
            return TextMeasure {
                hr: E_POINTER.0,
                ..Default::default()
            };
        };
        match measure(factory, format, text, settings) {
            Ok((width, height)) => TextMeasure {
                width,
                height,
                hr: 0,
            },
            Err(e) => TextMeasure {
                hr: e.code().0,
                ..Default::default()
            },
        }
    }
}

pub(super) fn create_layout(
    factory: &IDWriteFactory2,
    format: &IDWriteTextFormat1,
    text: &[u16],
    width: f32,
    height: f32,
) -> Result<IDWriteTextLayout> {
    let base: &IDWriteFactory = factory;
    // SAFETY: text slice is alive for the SDK call; DirectWrite retains its
    // own layout/text/format references.
    unsafe { base.CreateTextLayout(text, format, width, height) }
}

/// Use the same layout and overhang origin for both drawing backends.
pub(super) fn prepare_draw_layout(
    factory: &IDWriteFactory2,
    format: &IDWriteTextFormat1,
    text: &[u16],
    rect: Rect,
    direction: TextDirection,
) -> Result<(IDWriteTextLayout, Vector2)> {
    let layout = create_layout(
        factory,
        format,
        text,
        (rect.right - rect.left) as f32,
        (rect.bottom - rect.top) as f32,
    )?;
    let vertical = matches!(
        direction,
        TextDirection::VerticalLtr | TextDirection::VerticalRtl
    );
    let mut origin = Vector2 {
        x: rect.left as f32,
        y: rect.top as f32,
    };
    // SAFETY: the layout is owned by this call, on the creating UI thread.
    // Preserve the original D2D setter order and overhang policy.
    unsafe {
        if vertical {
            let _ = layout.SetReadingDirection(DWRITE_READING_DIRECTION_TOP_TO_BOTTOM);
            let _ = layout.SetFlowDirection(if direction == TextDirection::VerticalLtr {
                DWRITE_FLOW_DIRECTION_LEFT_TO_RIGHT
            } else {
                DWRITE_FLOW_DIRECTION_RIGHT_TO_LEFT
            });
        } else {
            let _ = layout.SetReadingDirection(DWRITE_READING_DIRECTION_LEFT_TO_RIGHT);
            let _ = layout.SetFlowDirection(DWRITE_FLOW_DIRECTION_TOP_TO_BOTTOM);
        }
        if direction != TextDirection::Horizontal {
            let overhang = layout.GetOverhangMetrics().unwrap_or_default();
            if !vertical && overhang.left > 0.0 {
                origin.x += overhang.left;
            }
            if vertical && overhang.top > 0.0 {
                origin.y += overhang.top;
            }
        }
    }
    Ok((layout, origin))
}

fn measure(
    factory: &IDWriteFactory2,
    format: &IDWriteTextFormat1,
    text: &[u16],
    s: &TextMeasureSettings,
) -> Result<(i32, i32)> {
    let mut layout = create_layout(
        factory,
        format,
        text,
        if s.vertical { 0.0 } else { s.max_width as f32 },
        if s.vertical { s.max_height as f32 } else { 0.0 },
    )?;
    // SAFETY: layouts are owned and the metrics structures are SDK outputs.
    unsafe {
        let set_vertical = |layout: &IDWriteTextLayout| -> Result<()> {
            layout.SetReadingDirection(DWRITE_READING_DIRECTION_TOP_TO_BOTTOM)?;
            layout.SetFlowDirection(if s.left_to_right {
                DWRITE_FLOW_DIRECTION_LEFT_TO_RIGHT
            } else {
                DWRITE_FLOW_DIRECTION_RIGHT_TO_LEFT
            })
        };
        if s.vertical {
            set_vertical(&layout)?;
        }
        let mut metrics = DWRITE_TEXT_METRICS::default();
        layout.GetMetrics(&mut metrics)?;
        let mut width = metrics.widthIncludingTrailingWhitespace.ceil() as i32;
        let mut height = metrics.height.ceil() as i32;
        // Horizontal lists preserve natural advance and line height, no ink
        // padding, even for color emoji.
        if s.horizontal {
            return Ok((width, height));
        }
        if s.vertical {
            layout = create_layout(
                factory,
                format,
                text,
                metrics.widthIncludingTrailingWhitespace,
                if s.max_height == 0 {
                    metrics.height
                } else {
                    s.max_height as f32
                },
            )?;
            set_vertical(&layout)?;
        } else {
            layout.SetMaxWidth(if s.max_width == 0 {
                metrics.widthIncludingTrailingWhitespace
            } else {
                s.max_width as f32
            })?;
            layout.SetMaxHeight(metrics.height)?;
        }
        let overhang = layout.GetOverhangMetrics()?;
        if overhang.left > 0.0 {
            width += (overhang.left + 1.0) as i32;
        }
        if overhang.right > 0.0 {
            width += (overhang.right + 1.0) as i32;
        }
        let vertical_overhang = 0.0f32.max(overhang.top.max(overhang.bottom));
        if !s.automatic && vertical_overhang > 0.0 {
            height += 2 * vertical_overhang.ceil() as i32;
        }
        Ok((width, height))
    }
}
pub fn line_metrics(font_size: f32, linespacing: i32, baseline: i32) -> LineMetrics {
    if linespacing != 0 && baseline != 0 {
        LineMetrics {
            height: (font_size * linespacing as f32 / 100.0).round() as i32,
            baseline: (font_size * baseline as f32 / 100.0).round() as i32,
        }
    } else {
        automatic_metrics(font_size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn isolated_factory_replacement_does_not_drop_active_formats() {
        // SAFETY: independent DirectWrite factories and their formats are
        // acquired and released entirely on this test thread.
        let (first, second) = unsafe {
            (
                DWriteCreateFactory::<IDWriteFactory2>(DWRITE_FACTORY_TYPE_ISOLATED).unwrap(),
                DWriteCreateFactory::<IDWriteFactory2>(DWRITE_FACTORY_TYPE_ISOLATED).unwrap(),
            )
        };
        assert_ne!(raw(&first), raw(&second));
        let mut graphics = new_text_graphics();
        graphics.replace_factory(Some(first));
        let style = weasel_core::Style {
            font_face: "Segoe UI".encode_utf16().collect(),
            ..Default::default()
        };
        graphics.configure_fonts(
            &style,
            &style,
            weasel_core::candidate::chrome::FontSizes {
                candidate: 14,
                label: 0,
                comment: 0,
            },
            96.0 / 72.0,
        );
        let before = graphics.active_handles().candidate;
        assert_ne!(before, 0);
        graphics.replace_factory(Some(second));
        assert_eq!(graphics.active_handles().candidate, before);
        graphics.clear_cache();
        assert_eq!(graphics.active_handles().candidate, 0);
    }
    #[test]
    fn line_box_and_explicit_spacing_are_compatible() {
        let automatic = line_metrics(20.0, 0, 0);
        assert_eq!((automatic.height, automatic.baseline), (24, 19));
        let explicit = line_metrics(20.0, 125, 75);
        assert_eq!((explicit.height, explicit.baseline), (25, 15));
    }
}
