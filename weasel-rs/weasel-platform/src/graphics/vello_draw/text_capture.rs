//! Adapt DirectWrite's synchronous text-renderer callbacks to Vello's
//! portable glyph and decoration primitives. Foreign buffers never escape
//! the callback, and the font fragments have RAII ownership.
use std::{
    collections::VecDeque,
    ffi::c_void,
    sync::{Arc, Mutex},
};
use weasel_render::vello_backend::{
    Affine, Blob, FontData, Glyph, GlyphRun, Point, TextDecoration, TextPrimitive,
};
use windows::{
    Win32::{
        Foundation::{E_FAIL, E_NOTIMPL, E_POINTER},
        Graphics::DirectWrite::*,
    },
    core::{BOOL, Error, IUnknown, Interface, Ref, Result, implement},
};
use windows_numerics::Vector2;

pub(super) type Fonts = Arc<Mutex<VecDeque<(IDWriteFontFace, FontData)>>>;
struct Fragment<'a> {
    stream: &'a IDWriteFontFileStream,
    context: *mut c_void,
}
impl Drop for Fragment<'_> {
    fn drop(&mut self) {
        // SAFETY: the fragment was obtained from this stream and is released once.
        unsafe { self.stream.ReleaseFileFragment(self.context) }
    }
}
fn font_data(face: &IDWriteFontFace, fonts: &Fonts) -> Result<FontData> {
    if let Some((_, data)) = fonts
        .lock()
        .map_err(|_| Error::from_hresult(E_FAIL))?
        .iter()
        .find(|(key, _)| key == face)
    {
        return Ok(data.clone());
    }
    // SAFETY: all COM leases are owned, the file reference key outlives stream
    // creation, and the fragment guard releases the SDK's borrowed memory.
    let data = unsafe {
        let mut count = 0;
        face.GetFiles(&mut count, None)?;
        if count != 1 {
            return Err(E_NOTIMPL.into());
        }
        let mut file = None;
        face.GetFiles(&mut count, Some(&mut file))?;
        let file = file.ok_or_else(|| Error::from_hresult(E_POINTER))?;
        let (mut key, mut key_size) = (std::ptr::null_mut(), 0);
        file.GetReferenceKey(&mut key, &mut key_size)?;
        let stream = file.GetLoader()?.CreateStreamFromKey(key, key_size)?;
        let size = stream.GetFileSize()?;
        if size == 0 || size > 128 * 1024 * 1024 {
            return Err(E_FAIL.into());
        }
        let (mut bytes, mut context) = (std::ptr::null_mut(), std::ptr::null_mut());
        stream.ReadFileFragment(&mut bytes, 0, size, &mut context)?;
        let _fragment = Fragment {
            stream: &stream,
            context,
        };
        if bytes.is_null() {
            return Err(E_POINTER.into());
        }
        let data = std::slice::from_raw_parts(bytes.cast::<u8>(), size as usize).to_vec();
        FontData::new(Blob::from(data), face.GetIndex())
    };
    let mut cache = fonts.lock().map_err(|_| Error::from_hresult(E_FAIL))?;
    if cache.len() >= 24 {
        cache.pop_front();
    }
    cache.push_back((face.clone(), data.clone()));
    Ok(data)
}
/// Owned DirectWrite services used by synchronous layout callbacks.
#[derive(Clone)]
pub(super) struct CaptureServices {
    factory: IDWriteFactory4,
    analyzer: IDWriteTextAnalyzer1,
}
impl CaptureServices {
    pub(super) fn new(factory: &IDWriteFactory2) -> Result<Self> {
        // SAFETY: the factory is live and used on its creating UI thread.
        let analyzer = unsafe { factory.CreateTextAnalyzer()? }.cast()?;
        Ok(Self {
            factory: factory.cast()?,
            analyzer,
        })
    }
    fn orientation(
        &self,
        x: f32,
        y: f32,
        angle: DWRITE_GLYPH_ORIENTATION_ANGLE,
        sideways: bool,
    ) -> Result<Affine> {
        let mut matrix = DWRITE_MATRIX::default();
        // SAFETY: DirectWrite writes exactly one matrix; translation is zero
        // for the analyzer1 overload, then the caller's baseline is applied.
        unsafe {
            self.analyzer
                .GetGlyphOrientationTransform(angle, sideways, &mut matrix)?;
        }
        Ok(Affine::translate((f64::from(x), f64::from(y)))
            * Affine::new([
                f64::from(matrix.m11),
                f64::from(matrix.m12),
                f64::from(matrix.m21),
                f64::from(matrix.m22),
                f64::from(matrix.dx),
                f64::from(matrix.dy),
            ]))
    }
    fn origins(&self, run: &DWRITE_GLYPH_RUN, mode: DWRITE_MEASURING_MODE) -> Result<Vec<Vector2>> {
        let mut origins = vec![Vector2::default(); run.glyphCount as usize];
        // SAFETY: SDK dwrite_3.h specifies _Out_writes_(glyphRun->glyphCount).
        // windows-rs currently projects that output as a single Vector2, so
        // use the generated vtable with a correctly sized initialized slice.
        // The borrowed callback run remains valid until this call returns.
        unsafe {
            (Interface::vtable(&self.factory).ComputeGlyphOrigins2)(
                Interface::as_raw(&self.factory),
                run,
                mode,
                Vector2::default(),
                std::ptr::null(),
                origins.as_mut_ptr(),
            )
            .ok()?;
        }
        Ok(origins)
    }
}

#[implement(IDWriteTextRenderer1)]
struct Capture {
    services: CaptureServices,
    fonts: Fonts,
    primitives: Arc<Mutex<Vec<TextPrimitive>>>,
    color: u32,
}
impl Capture_Impl {
    fn push(&self, primitive: TextPrimitive) -> Result<()> {
        self.primitives
            .lock()
            .map_err(|_| Error::from_hresult(E_FAIL))?
            .push(primitive);
        Ok(())
    }
    fn glyph_run(
        &self,
        x: f32,
        y: f32,
        angle: DWRITE_GLYPH_ORIENTATION_ANGLE,
        mode: DWRITE_MEASURING_MODE,
        run: *const DWRITE_GLYPH_RUN,
    ) -> Result<()> {
        // SAFETY: DirectWrite borrows the run and its arrays only for this callback.
        let run = unsafe { run.as_ref() }.ok_or_else(|| Error::from_hresult(E_POINTER))?;
        let n = run.glyphCount as usize;
        if n == 0 {
            return Ok(());
        }
        if run.glyphIndices.is_null() {
            return Err(E_POINTER.into());
        }
        let face = run
            .fontFace
            .as_ref()
            .ok_or_else(|| Error::from_hresult(E_POINTER))?;
        let font = font_data(face, &self.fonts)?;
        // SAFETY: the non-null index array contains n elements.
        let ids = unsafe { std::slice::from_raw_parts(run.glyphIndices, n) };
        let origins = self.services.origins(run, mode)?;
        let sideways = run.isSideways.as_bool();
        let orientation = self.services.orientation(x, y, angle, sideways)?;
        // DWrite's sideways run uses vertical metrics and rotates each glyph
        // left. Rotate the outline, not the baseline placement. Express both
        // in the run transform (rather than Vello per-glyph transforms) so
        // color and monochrome glyphs share the same coordinate space.
        let glyph_rotation = if sideways {
            Affine::new([0.0, -1.0, 1.0, 0.0, 0.0, 0.0])
        } else {
            Affine::IDENTITY
        };
        let inverse = glyph_rotation.inverse();
        let glyphs = ids
            .iter()
            .zip(origins)
            .map(|(&id, origin)| {
                let local = inverse * Point::new(f64::from(origin.x), f64::from(origin.y));
                Glyph {
                    id: u32::from(id),
                    x: local.x as f32,
                    y: local.y as f32,
                }
            })
            .collect();
        self.push(TextPrimitive::Glyphs(GlyphRun {
            font,
            size: run.fontEmSize,
            transform: orientation * glyph_rotation,
            glyph_transform: None,
            glyphs,
            color: self.color,
        }))
    }
    fn decoration(
        &self,
        x: f32,
        y: f32,
        angle: DWRITE_GLYPH_ORIENTATION_ANGLE,
        width: f32,
        offset: f32,
        thickness: f32,
    ) -> Result<()> {
        self.push(TextPrimitive::Decoration(TextDecoration {
            width,
            offset,
            thickness,
            transform: self.services.orientation(x, y, angle, false)?,
            color: self.color,
        }))
    }
    fn underline(
        &self,
        x: f32,
        y: f32,
        angle: DWRITE_GLYPH_ORIENTATION_ANGLE,
        underline: *const DWRITE_UNDERLINE,
    ) -> Result<()> {
        // SAFETY: DirectWrite supplies one borrowed structure for the callback.
        let line = unsafe { underline.as_ref() }.ok_or_else(|| Error::from_hresult(E_POINTER))?;
        self.decoration(x, y, angle, line.width, line.offset, line.thickness)
    }
    fn strikethrough(
        &self,
        x: f32,
        y: f32,
        angle: DWRITE_GLYPH_ORIENTATION_ANGLE,
        strikethrough: *const DWRITE_STRIKETHROUGH,
    ) -> Result<()> {
        // SAFETY: DirectWrite supplies one borrowed structure for the callback.
        let line =
            unsafe { strikethrough.as_ref() }.ok_or_else(|| Error::from_hresult(E_POINTER))?;
        self.decoration(x, y, angle, line.width, line.offset, line.thickness)
    }
}
impl IDWritePixelSnapping_Impl for Capture_Impl {
    fn IsPixelSnappingDisabled(&self, _: *const c_void) -> Result<BOOL> {
        Ok(true.into())
    }
    fn GetCurrentTransform(&self, _: *const c_void, matrix: *mut DWRITE_MATRIX) -> Result<()> {
        // SAFETY: DirectWrite provides one writable matrix.
        let matrix = unsafe { matrix.as_mut() }.ok_or_else(|| Error::from_hresult(E_POINTER))?;
        *matrix = DWRITE_MATRIX {
            m11: 1.0,
            m22: 1.0,
            ..Default::default()
        };
        Ok(())
    }
    fn GetPixelsPerDip(&self, _: *const c_void) -> Result<f32> {
        Ok(1.0)
    }
}
impl IDWriteTextRenderer_Impl for Capture_Impl {
    fn DrawGlyphRun(
        &self,
        _: *const c_void,
        x: f32,
        y: f32,
        mode: DWRITE_MEASURING_MODE,
        run: *const DWRITE_GLYPH_RUN,
        _: *const DWRITE_GLYPH_RUN_DESCRIPTION,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        self.glyph_run(x, y, DWRITE_GLYPH_ORIENTATION_ANGLE_0_DEGREES, mode, run)
    }
    fn DrawUnderline(
        &self,
        _: *const c_void,
        x: f32,
        y: f32,
        line: *const DWRITE_UNDERLINE,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        self.underline(x, y, DWRITE_GLYPH_ORIENTATION_ANGLE_0_DEGREES, line)
    }
    fn DrawStrikethrough(
        &self,
        _: *const c_void,
        x: f32,
        y: f32,
        line: *const DWRITE_STRIKETHROUGH,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        self.strikethrough(x, y, DWRITE_GLYPH_ORIENTATION_ANGLE_0_DEGREES, line)
    }
    fn DrawInlineObject(
        &self,
        _: *const c_void,
        _: f32,
        _: f32,
        _: Ref<IDWriteInlineObject>,
        _: BOOL,
        _: BOOL,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
}
impl IDWriteTextRenderer1_Impl for Capture_Impl {
    fn DrawGlyphRun(
        &self,
        _: *const c_void,
        x: f32,
        y: f32,
        angle: DWRITE_GLYPH_ORIENTATION_ANGLE,
        mode: DWRITE_MEASURING_MODE,
        run: *const DWRITE_GLYPH_RUN,
        _: *const DWRITE_GLYPH_RUN_DESCRIPTION,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        self.glyph_run(x, y, angle, mode, run)
    }
    fn DrawUnderline(
        &self,
        _: *const c_void,
        x: f32,
        y: f32,
        angle: DWRITE_GLYPH_ORIENTATION_ANGLE,
        line: *const DWRITE_UNDERLINE,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        self.underline(x, y, angle, line)
    }
    fn DrawStrikethrough(
        &self,
        _: *const c_void,
        x: f32,
        y: f32,
        angle: DWRITE_GLYPH_ORIENTATION_ANGLE,
        line: *const DWRITE_STRIKETHROUGH,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        self.strikethrough(x, y, angle, line)
    }
    fn DrawInlineObject(
        &self,
        _: *const c_void,
        _: f32,
        _: f32,
        _: DWRITE_GLYPH_ORIENTATION_ANGLE,
        _: Ref<IDWriteInlineObject>,
        _: BOOL,
        _: BOOL,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        // Inline objects have an external drawing callback and are not part
        // of the existing candidate scene. Keep explicit unsupported behavior.
        Err(E_NOTIMPL.into())
    }
}

pub(super) fn capture_layout(
    services: &CaptureServices,
    fonts: &Fonts,
    layout: &IDWriteTextLayout,
    origin: Vector2,
    color: u32,
) -> Result<Vec<TextPrimitive>> {
    let primitives = Arc::new(Mutex::new(Vec::new()));
    let renderer: IDWriteTextRenderer1 = Capture {
        services: services.clone(),
        fonts: fonts.clone(),
        primitives: primitives.clone(),
        color,
    }
    .into();
    // SAFETY: the layout and renderer outlive all synchronous callbacks.
    unsafe {
        layout.Draw(None, &renderer, origin.x, origin.y)?;
    }
    let result = std::mem::take(&mut *primitives.lock().map_err(|_| Error::from_hresult(E_FAIL))?);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use weasel_core::candidate::{layout::Rect, scene::TextDirection};
    use windows::core::w;

    fn layout(
        factory: &IDWriteFactory2,
        text: &str,
        direction: TextDirection,
        decorate: bool,
    ) -> (IDWriteTextLayout, Vector2) {
        // SAFETY: the factory and layout are owned on this test thread.
        let format = unsafe {
            factory.CreateTextFormat(
                w!("Microsoft YaHei UI"),
                None::<&IDWriteFontCollection>,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                24.0,
                w!("zh-CN"),
            )
        }
        .unwrap()
        .cast::<IDWriteTextFormat1>()
        .unwrap();
        let text = text.encode_utf16().collect::<Vec<_>>();
        let (layout, origin) = super::super::super::text::prepare_draw_layout(
            factory,
            &format,
            &text,
            Rect {
                left: 8,
                top: 8,
                right: 300,
                bottom: 300,
            },
            direction,
        )
        .unwrap();
        if decorate {
            // SAFETY: the range is bounded by the UTF-16 string.
            unsafe {
                layout
                    .SetUnderline(
                        true,
                        DWRITE_TEXT_RANGE {
                            startPosition: 0,
                            length: text.len() as u32,
                        },
                    )
                    .unwrap();
                layout
                    .SetStrikethrough(
                        true,
                        DWRITE_TEXT_RANGE {
                            startPosition: 0,
                            length: text.len() as u32,
                        },
                    )
                    .unwrap();
            }
        }
        (layout, origin)
    }

    #[test]
    fn native_layout_reports_upright_cjk_and_rotated_latin() {
        // SAFETY: the isolated factory and callbacks stay on this test thread.
        let factory =
            unsafe { DWriteCreateFactory::<IDWriteFactory2>(DWRITE_FACTORY_TYPE_ISOLATED) }
                .unwrap();
        let services = CaptureServices::new(&factory).unwrap();
        let fonts = Fonts::default();
        for direction in [TextDirection::VerticalLtr, TextDirection::VerticalRtl] {
            for (text, upright) in [
                ("中文、。", true),
                ("ABC", false),
                ("日本語", true),
                ("한글", true),
            ] {
                let (layout, origin) = layout(&factory, text, direction, false);
                let primitives =
                    capture_layout(&services, &fonts, &layout, origin, 0xff000000).unwrap();
                let glyphs = primitives
                    .iter()
                    .filter_map(|primitive| match primitive {
                        TextPrimitive::Glyphs(run) => Some(run),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                assert!(!glyphs.is_empty(), "{text}");
                for run in glyphs {
                    let [a, b, _, _, _, _] = run.transform.as_coeffs();
                    assert!(
                        if upright {
                            (a - 1.0).abs() < 0.01 && b.abs() < 0.01
                        } else {
                            a.abs() < 0.01 && (b - 1.0).abs() < 0.01
                        },
                        "{text}: {:?}",
                        run.transform
                    );
                    assert!(
                        run.glyphs
                            .iter()
                            .all(|glyph| glyph.x.is_finite() && glyph.y.is_finite())
                    );
                }
            }
        }
    }

    #[test]
    fn underline_and_strike_follow_the_native_baseline() {
        // SAFETY: the isolated factory and callbacks stay on this test thread.
        let factory =
            unsafe { DWriteCreateFactory::<IDWriteFactory2>(DWRITE_FACTORY_TYPE_ISOLATED) }
                .unwrap();
        let services = CaptureServices::new(&factory).unwrap();
        let fonts = Fonts::default();
        for direction in [
            TextDirection::Horizontal,
            TextDirection::VerticalLtr,
            TextDirection::VerticalRtl,
        ] {
            let (layout, origin) = layout(&factory, "中文ABC", direction, true);
            let primitives =
                capture_layout(&services, &fonts, &layout, origin, 0xff000000).unwrap();
            let lines = primitives
                .iter()
                .filter_map(|primitive| match primitive {
                    TextPrimitive::Decoration(line) => Some(line),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert!(lines.len() >= 2);
            assert!(lines.iter().any(|line| line.offset > 0.0));
            assert!(lines.iter().any(|line| line.offset < 0.0));
            for line in lines {
                assert!(line.width > 0.0 && line.thickness > 0.0);
                let [a, b, _, _, _, _] = line.transform.as_coeffs();
                assert!(
                    if direction == TextDirection::Horizontal {
                        a.abs() > 0.99 && b.abs() < 0.01
                    } else {
                        a.abs() < 0.01 && b.abs() > 0.99
                    },
                    "{direction:?}: {:?}",
                    line.transform
                );
            }
        }
    }
}
