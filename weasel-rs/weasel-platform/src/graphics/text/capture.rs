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
    normalize_font_axes,
};
use windows::{
    Win32::{
        Foundation::{E_FAIL, E_NOTIMPL, E_POINTER},
        Graphics::DirectWrite::*,
    },
    core::{BOOL, Error, IUnknown, Interface, Ref, Result, implement},
};
use windows_numerics::Vector2;

mod outline;

mod font;
pub(in crate::graphics) use font::Fonts;
#[cfg(all(test, feature = "independent-renderer", feature = "vello-gpu"))]
pub(in crate::graphics) use font::font_cache_report;
use font::font_data;
#[cfg(test)]
use font::{FontFragment, LocalFontFragment};

/// Owned DirectWrite services used by synchronous layout callbacks.
#[derive(Clone)]
pub(in crate::graphics) struct CaptureServices {
    factory: IDWriteFactory4,
    analyzer: IDWriteTextAnalyzer1,
}
impl CaptureServices {
    pub(in crate::graphics) fn new(factory: &IDWriteFactory2) -> Result<Self> {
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
        let sideways = run.isSideways.as_bool();
        let orientation = self.services.orientation(x, y, angle, sideways)?;
        // SAFETY: DirectWrite supplies a live font face for this callback.
        if unsafe { face.GetSimulations() } != DWRITE_FONT_SIMULATIONS_NONE {
            // Native outline capture preserves the exact synthetic weight and
            // slant, including vertical and right-to-left positioning.
            // SAFETY: the SDK owns the run and its glyph arrays until return.
            for primitive in outline::simulated_primitives(
                &self.services.factory,
                face,
                run,
                mode,
                orientation,
                self.color,
            )? {
                self.push(primitive)?;
            }
            return Ok(());
        }
        let font = font_data(face, &self.fonts)?;
        // SAFETY: the non-null index array contains n elements.
        let ids = unsafe { std::slice::from_raw_parts(run.glyphIndices, n) };
        let origins = self.services.origins(run, mode)?;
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
            font: font.data,
            normalized_coords: font.normalized_coords,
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

pub(in crate::graphics) fn capture_layout(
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
mod tests;
