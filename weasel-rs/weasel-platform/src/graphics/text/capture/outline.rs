//! Capture DirectWrite's exact glyph outlines for simulated bold/oblique
//! faces; Vello fills the resulting portable paths on the GPU.
use std::sync::{Arc, Mutex};
use weasel_render::vello_backend::{Affine, BezPath, Fill, TextOutline, TextPrimitive};
use windows::{
    Win32::{
        Foundation::{DWRITE_E_NOCOLOR, E_FAIL, E_NOTIMPL, E_POINTER},
        Graphics::{Direct2D::Common::*, DirectWrite::*},
    },
    core::{Error, Result, implement},
};
use windows_numerics::Vector2;

struct OutlineState {
    path: BezPath,
    fill: Fill,
    failed: bool,
}
impl Default for OutlineState {
    fn default() -> Self {
        Self {
            path: BezPath::new(),
            fill: Fill::NonZero,
            failed: false,
        }
    }
}
#[implement(ID2D1SimplifiedGeometrySink)]
struct OutlineSink(Arc<Mutex<OutlineState>>);
impl ID2D1SimplifiedGeometrySink_Impl for OutlineSink_Impl {
    fn SetFillMode(&self, mode: D2D1_FILL_MODE) {
        if let Ok(mut state) = self.0.lock() {
            let fill = if mode == D2D1_FILL_MODE_WINDING {
                Fill::NonZero
            } else if mode == D2D1_FILL_MODE_ALTERNATE {
                Fill::EvenOdd
            } else {
                state.failed = true;
                return;
            };
            if !state.path.is_empty() && state.fill != fill {
                state.failed = true;
            } else {
                state.fill = fill;
            }
        }
    }
    fn SetSegmentFlags(&self, _: D2D1_PATH_SEGMENT) {}
    fn BeginFigure(&self, start: &Vector2, begin: D2D1_FIGURE_BEGIN) {
        if let Ok(mut state) = self.0.lock() {
            if begin != D2D1_FIGURE_BEGIN_FILLED {
                state.failed = true;
            } else {
                state.path.move_to((f64::from(start.x), f64::from(start.y)));
            }
        }
    }
    fn AddLines(&self, points: *const Vector2, count: u32) {
        if count == 0 {
            return;
        }
        if let Ok(mut state) = self.0.lock() {
            if points.is_null() {
                state.failed = true;
                return;
            }
            // SAFETY: the SDK borrows count points only for this callback.
            for point in unsafe { std::slice::from_raw_parts(points, count as usize) } {
                state.path.line_to((f64::from(point.x), f64::from(point.y)));
            }
        }
    }
    fn AddBeziers(&self, segments: *const D2D1_BEZIER_SEGMENT, count: u32) {
        if count == 0 {
            return;
        }
        if let Ok(mut state) = self.0.lock() {
            if segments.is_null() {
                state.failed = true;
                return;
            }
            // SAFETY: the SDK borrows count cubic segments only for this callback.
            for segment in unsafe { std::slice::from_raw_parts(segments, count as usize) } {
                let point = |p: Vector2| (f64::from(p.x), f64::from(p.y));
                state.path.curve_to(
                    point(segment.point1),
                    point(segment.point2),
                    point(segment.point3),
                );
            }
        }
    }
    fn EndFigure(&self, end: D2D1_FIGURE_END) {
        if let Ok(mut state) = self.0.lock()
            && end == D2D1_FIGURE_END_CLOSED
        {
            state.path.close_path();
        }
    }
    fn Close(&self) -> Result<()> {
        let state = self.0.lock().map_err(|_| Error::from_hresult(E_FAIL))?;
        if state.failed {
            Err(E_FAIL.into())
        } else {
            Ok(())
        }
    }
}

/// Translate simulated color runs through DirectWrite itself. COLR layers
/// use their native outlines, placements and palette colors. Non-color
/// runs return DWRITE_E_NOCOLOR and use the original native outline.
pub(super) fn simulated_primitives(
    factory: &IDWriteFactory4,
    face: &IDWriteFontFace,
    run: &DWRITE_GLYPH_RUN,
    mode: DWRITE_MEASURING_MODE,
    transform: Affine,
    foreground: u32,
) -> Result<Vec<TextPrimitive>> {
    let outline_formats = DWRITE_GLYPH_IMAGE_FORMATS_TRUETYPE
        | DWRITE_GLYPH_IMAGE_FORMATS_CFF
        | DWRITE_GLYPH_IMAGE_FORMATS_COLR;
    let bitmap_formats = DWRITE_GLYPH_IMAGE_FORMATS_SVG
        | DWRITE_GLYPH_IMAGE_FORMATS_PNG
        | DWRITE_GLYPH_IMAGE_FORMATS_JPEG
        | DWRITE_GLYPH_IMAGE_FORMATS_TIFF
        | DWRITE_GLYPH_IMAGE_FORMATS_PREMULTIPLIED_B8G8R8A8;
    // SAFETY: the original callback run and its face are live. The color
    // enumerator owns each current layer until MoveNext or drop.
    let layers = match unsafe {
        factory.TranslateColorGlyphRun(
            Vector2::default(),
            run,
            None,
            outline_formats | bitmap_formats,
            mode,
            None,
            0,
        )
    } {
        Ok(layers) => layers,
        Err(error) if error.code() == DWRITE_E_NOCOLOR => {
            return Ok(vec![TextPrimitive::Outline(native_outline(
                face, run, transform, foreground,
            )?)]);
        }
        Err(error) => return Err(error),
    };
    let mut primitives = Vec::new();
    // SAFETY: each layer and its borrowed run arrays are consumed synchronously,
    // before the enumerator advances. Vello owns all captured path data.
    unsafe {
        while layers.MoveNext()?.as_bool() {
            let layer = layers
                .GetCurrentRun()?
                .as_ref()
                .ok_or_else(|| Error::from_hresult(E_POINTER))?;
            if (layer.glyphImageFormat & outline_formats).0 == 0 {
                // Bitmap/SVG simulation has no vector outline equivalent.
                // Do not flatten or silently strip the color image.
                return Err(E_NOTIMPL.into());
            }
            let base = &layer.Base;
            let face = base
                .glyphRun
                .fontFace
                .as_ref()
                .ok_or_else(|| Error::from_hresult(E_POINTER))?;
            let color = if base.paletteIndex == u16::MAX {
                foreground
            } else {
                let rgb = base.runColor;
                let byte = |channel: f32| (channel.clamp(0.0, 1.0) * 255.0).round() as u32;
                byte(rgb.r)
                    | (byte(rgb.g) << 8)
                    | (byte(rgb.b) << 16)
                    | (byte(rgb.a * ((foreground >> 24) as f32 / 255.0)) << 24)
            };
            let layer_transform = transform
                * Affine::translate((
                    f64::from(base.baselineOriginX),
                    f64::from(base.baselineOriginY),
                ));
            primitives.push(TextPrimitive::Outline(native_outline(
                face,
                &base.glyphRun,
                layer_transform,
                color,
            )?));
        }
    }
    Ok(primitives)
}

/// Draw an exact native outline. The transform carries the run orientation;
/// DirectWrite has already applied sideways glyph rotation and simulations.
pub(super) fn native_outline(
    face: &IDWriteFontFace,
    run: &DWRITE_GLYPH_RUN,
    transform: Affine,
    color: u32,
) -> Result<TextOutline> {
    if run.glyphCount == 0 {
        return Ok(TextOutline {
            path: BezPath::new(),
            fill: Fill::NonZero,
            transform,
            color,
        });
    }
    if run.glyphIndices.is_null() {
        return Err(E_POINTER.into());
    }
    let state = Arc::new(Mutex::new(OutlineState::default()));
    let sink: ID2D1SimplifiedGeometrySink = OutlineSink(state.clone()).into();
    // SAFETY: all run arrays and the face are valid until the synchronous
    // SDK call returns. The owned sink copies points, never retaining them.
    unsafe {
        face.GetGlyphRunOutline(
            run.fontEmSize,
            run.glyphIndices,
            (!run.glyphAdvances.is_null()).then_some(run.glyphAdvances),
            (!run.glyphOffsets.is_null()).then_some(run.glyphOffsets),
            run.glyphCount,
            run.isSideways.as_bool(),
            !run.bidiLevel.is_multiple_of(2),
            &sink,
        )?;
        sink.Close()?;
    }
    let mut captured = state.lock().map_err(|_| Error::from_hresult(E_FAIL))?;
    if captured.failed {
        return Err(E_FAIL.into());
    }
    Ok(TextOutline {
        path: std::mem::take(&mut captured.path),
        fill: captured.fill,
        transform,
        color,
    })
}
