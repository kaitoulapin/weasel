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

#[derive(Clone)]
pub(in crate::graphics) struct CapturedFont {
    data: FontData,
    normalized_coords: Vec<i16>,
}

pub(in crate::graphics) type Fonts = Arc<Mutex<VecDeque<(IDWriteFontFace, CapturedFont)>>>;
#[cfg(test)]
pub(in crate::graphics) fn font_cache_report(fonts: &Fonts) -> (usize, usize, usize) {
    let cache = fonts.lock().unwrap();
    let mut ids = std::collections::HashSet::new();
    let bytes = cache
        .iter()
        .map(|(_, font)| &font.data.data)
        .filter(|blob| ids.insert(blob.id()))
        .map(|blob| blob.as_ref().len())
        .sum();
    (cache.len(), ids.len(), bytes)
}
/// Owns the DirectWrite fragment lock and the stream. No pointer escapes the
/// lock's lifetime, including when a glyph run outlives its layout/cache.
struct FontFragment {
    stream: IDWriteFontFileStream,
    context: *mut c_void,
    bytes: std::ptr::NonNull<u8>,
    len: usize,
}
impl FontFragment {
    fn read(stream: IDWriteFontFileStream) -> Result<Self> {
        // SAFETY: the stream is owned and its successful fragment acquisition
        // is paired with exactly one release, including the null-pointer case.
        unsafe {
            let size = stream.GetFileSize()?;
            if size == 0 || size > 128 * 1024 * 1024 {
                return Err(E_FAIL.into());
            }
            let (mut bytes, mut context) = (std::ptr::null_mut(), std::ptr::null_mut());
            stream.ReadFileFragment(&mut bytes, 0, size, &mut context)?;
            let Some(bytes) = std::ptr::NonNull::new(bytes.cast::<u8>()) else {
                stream.ReleaseFileFragment(context);
                return Err(E_POINTER.into());
            };
            Ok(Self {
                stream,
                context,
                bytes,
                len: size as usize,
            })
        }
    }
    fn bytes(&self) -> &[u8] {
        // SAFETY: DirectWrite supplies a read-only fragment of this length,
        // retained by the owned lease until Drop. Length is bounded above.
        unsafe { std::slice::from_raw_parts(self.bytes.as_ptr(), self.len) }
    }
}
impl Drop for FontFragment {
    fn drop(&mut self) {
        // SAFETY: the context was obtained from this stream; release once.
        unsafe { self.stream.ReleaseFileFragment(self.context) }
    }
}

/// Only used for the system local-file loader, not arbitrary custom streams.
/// The SDK's read-only locked fragment can be shared like immutable font bytes.
struct LocalFontFragment(FontFragment);
// SAFETY: IDWriteFontFileStream is Send + Sync in windows-rs, and DirectWrite
// documents that stream methods can be called concurrently from any thread.
// The context is opaque and is only returned to that stream, never dereferenced.
unsafe impl Send for LocalFontFragment {}
// SAFETY: the system-loader fragment is immutable while locked, and the last
// Arc owner alone releases it, after all borrowed byte slices have ended.
unsafe impl Sync for LocalFontFragment {}
impl AsRef<[u8]> for LocalFontFragment {
    fn as_ref(&self) -> &[u8] {
        self.0.bytes()
    }
}

fn face_coordinates(face: &IDWriteFontFace, data: &FontData) -> Result<Vec<i16>> {
    let Ok(variable) = face.cast::<IDWriteFontFace5>() else {
        return Ok(Vec::new());
    };
    // SAFETY: the font face is owned on this thread; the generated projection
    // passes the slice and its exact length to DirectWrite.
    let axes = unsafe {
        if !variable.HasVariations().as_bool() {
            return Ok(Vec::new());
        }
        let mut values =
            vec![DWRITE_FONT_AXIS_VALUE::default(); variable.GetFontAxisValueCount() as usize];
        variable.GetFontAxisValues(&mut values)?;
        values
    };
    let axes = axes
        .iter()
        .map(|axis| (axis.axisTag.0.to_le_bytes(), axis.value))
        .collect::<Vec<_>>();
    normalize_font_axes(data, &axes).map_err(|error| Error::new(E_FAIL, error))
}

fn font_data(face: &IDWriteFontFace, fonts: &Fonts) -> Result<CapturedFont> {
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
        let loader = file.GetLoader()?;
        let fragment = FontFragment::read(loader.CreateStreamFromKey(key, key_size)?)?;
        let blob = if cfg!(feature = "vello-gpu")
            && std::env::var_os("WEASEL_VELLO_FONT_COPY").is_none()
            && loader.cast::<IDWriteLocalFontFileLoader>().is_ok()
        {
            Blob::new(Arc::new(LocalFontFragment(fragment)))
        } else {
            Blob::from(fragment.bytes().to_vec())
        };
        FontData::new(blob, face.GetIndex())
    };
    let normalized_coords = face_coordinates(face, &data)?;
    let data = CapturedFont {
        data,
        normalized_coords,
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
mod tests {
    use super::*;
    use weasel_core::candidate::{layout::Rect, scene::TextDirection};
    use windows::core::w;

    #[test]
    fn local_font_fragment_outlives_file_and_factory_and_drops_on_another_thread() {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        let path = std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap())
            .join("Fonts")
            .join("arial.ttf");
        let expected = std::fs::read(&path).unwrap();
        let path = path
            .as_os_str()
            .encode_wide()
            .chain([0])
            .collect::<Vec<_>>();
        // SAFETY: path is terminated, factory/file/key remain alive through
        // the stream acquisition, and the returned fragment owns the stream.
        let blob = unsafe {
            let factory =
                DWriteCreateFactory::<IDWriteFactory2>(DWRITE_FACTORY_TYPE_ISOLATED).unwrap();
            let file = factory
                .CreateFontFileReference(PCWSTR(path.as_ptr()), None)
                .unwrap();
            let loader = file.GetLoader().unwrap();
            assert!(loader.cast::<IDWriteLocalFontFileLoader>().is_ok());
            let (mut key, mut size) = (std::ptr::null_mut(), 0);
            file.GetReferenceKey(&mut key, &mut size).unwrap();
            let stream = loader.CreateStreamFromKey(key, size).unwrap();
            Blob::new(Arc::new(LocalFontFragment(
                FontFragment::read(stream).unwrap(),
            )))
        };
        let cloned = blob.clone();
        assert_eq!(blob.as_ref(), expected.as_slice());
        drop(blob);
        std::thread::spawn(move || {
            assert_eq!(cloned.as_ref(), expected.as_slice());
            // Last owner releases the fragment and stream on this thread.
            drop(cloned);
        })
        .join()
        .unwrap();
    }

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
    fn variable_layout_uses_native_axis_values() {
        // SAFETY: the isolated factory is owned by this test thread.
        let factory =
            unsafe { DWriteCreateFactory::<IDWriteFactory2>(DWRITE_FACTORY_TYPE_ISOLATED) }
                .unwrap();
        let services = CaptureServices::new(&factory).unwrap();
        let fonts = Fonts::default();
        // SAFETY: factory and layout are owned on this test thread.
        let format = unsafe {
            factory.CreateTextFormat(
                w!("Bahnschrift"),
                None::<&IDWriteFontCollection>,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                24.0,
                w!("en-US"),
            )
        }
        .unwrap();
        let text = "WideABC".encode_utf16().collect::<Vec<_>>();
        let mut locations = Vec::new();
        for (weight, width) in [(300.0, 75.0), (700.0, 100.0)] {
            // SAFETY: the text and native format remain live for creation.
            let layout = unsafe { factory.CreateTextLayout(&text, &format, 300.0, 80.0) }.unwrap();
            let native = layout.cast::<IDWriteTextLayout4>().unwrap();
            // SAFETY: range is bounded by the native UTF-16 layout.
            unsafe {
                native
                    .SetFontAxisValues(
                        &[
                            DWRITE_FONT_AXIS_VALUE {
                                axisTag: DWRITE_FONT_AXIS_TAG_WEIGHT,
                                value: weight,
                            },
                            DWRITE_FONT_AXIS_VALUE {
                                axisTag: DWRITE_FONT_AXIS_TAG_WIDTH,
                                value: width,
                            },
                        ],
                        DWRITE_TEXT_RANGE {
                            startPosition: 0,
                            length: text.len() as u32,
                        },
                    )
                    .unwrap();
            }
            let primitives =
                capture_layout(&services, &fonts, &layout, Vector2::default(), 0xff000000).unwrap();
            let mut runs = primitives
                .into_iter()
                .filter_map(|primitive| match primitive {
                    TextPrimitive::Glyphs(run) => Some(run),
                    _ => None,
                });
            let run = runs.next().unwrap();
            assert!(
                run.normalized_coords.len() >= 2,
                "Bahnschrift axes not captured"
            );
            locations.push(run.normalized_coords);
        }
        assert_ne!(locations[0], locations[1]);
        assert!(
            locations
                .iter()
                .all(|value| value.iter().any(|coordinate| *coordinate != 0))
        );
    }

    #[test]
    fn simulated_faces_emit_actual_native_outlines() {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        // SAFETY: the isolated factory is owned by this test thread.
        let factory =
            unsafe { DWriteCreateFactory::<IDWriteFactory2>(DWRITE_FACTORY_TYPE_ISOLATED) }
                .unwrap();
        let file = std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap())
            .join("Fonts")
            .join("arial.ttf");
        let file = file
            .as_os_str()
            .encode_wide()
            .chain([0])
            .collect::<Vec<_>>();
        // SAFETY: the null-terminated path and file references are live.
        let file = unsafe { factory.CreateFontFileReference(PCWSTR(file.as_ptr()), None) }.unwrap();
        let mut shapes = Vec::new();
        for simulation in [
            DWRITE_FONT_SIMULATIONS_NONE,
            DWRITE_FONT_SIMULATIONS_BOLD,
            DWRITE_FONT_SIMULATIONS_OBLIQUE,
            DWRITE_FONT_SIMULATIONS_BOLD | DWRITE_FONT_SIMULATIONS_OBLIQUE,
        ] {
            // SAFETY: the font file and factory are valid for face creation.
            let face = unsafe {
                factory.CreateFontFace(
                    DWRITE_FONT_FACE_TYPE_TRUETYPE,
                    &[Some(file.clone())],
                    0,
                    simulation,
                )
            }
            .unwrap();
            // SAFETY: the font face is live.
            let actual = unsafe { face.GetSimulations() };
            assert_eq!(actual, simulation);
            let chars = [u32::from('A'), u32::from('B')];
            let mut ids = [0u16; 2];
            // SAFETY: both arrays contain exactly two entries.
            unsafe {
                face.GetGlyphIndices(chars.as_ptr(), chars.len() as u32, ids.as_mut_ptr())
                    .unwrap();
            }
            let run = DWRITE_GLYPH_RUN {
                fontEmSize: 32.0,
                glyphCount: ids.len() as u32,
                glyphIndices: ids.as_ptr(),
                ..Default::default()
            };
            let shape = outline::native_outline(&face, &run, Affine::IDENTITY, 0xff000000).unwrap();
            assert!(!shape.path.is_empty());
            shapes.push(shape.path);
        }
        for shape in shapes.iter().skip(1) {
            assert_ne!(shape.elements(), shapes[0].elements());
        }
        // The actual layout callback, not just a manually created run, must
        // select the outline primitive for an algorithmic italic face.
        // SAFETY: the factory remains live on this thread.
        let format = unsafe {
            factory.CreateTextFormat(
                w!("KaiTi"),
                None::<&IDWriteFontCollection>,
                DWRITE_FONT_WEIGHT_BOLD,
                DWRITE_FONT_STYLE_ITALIC,
                DWRITE_FONT_STRETCH_NORMAL,
                24.0,
                w!("zh-CN"),
            )
        }
        .unwrap();
        let text = "中文".encode_utf16().collect::<Vec<_>>();
        // SAFETY: native format and UTF-16 input remain live for creation.
        let layout = unsafe { factory.CreateTextLayout(&text, &format, 300.0, 80.0) }.unwrap();
        let primitives = capture_layout(
            &CaptureServices::new(&factory).unwrap(),
            &Fonts::default(),
            &layout,
            Vector2::default(),
            0xff000000,
        )
        .unwrap();
        assert!(
            primitives
                .iter()
                .any(|primitive| matches!(primitive, TextPrimitive::Outline(_)))
        );
    }

    #[test]
    fn simulated_emoji_retains_native_palette_layers() {
        // SAFETY: the isolated factory and its layouts stay on this test thread.
        let factory =
            unsafe { DWriteCreateFactory::<IDWriteFactory2>(DWRITE_FACTORY_TYPE_ISOLATED) }
                .unwrap();
        // SAFETY: the native factory is live; the requested color font is part of Windows.
        let format = unsafe {
            factory.CreateTextFormat(
                w!("Segoe UI Emoji"),
                None::<&IDWriteFontCollection>,
                DWRITE_FONT_WEIGHT_BOLD,
                DWRITE_FONT_STYLE_ITALIC,
                DWRITE_FONT_STRETCH_NORMAL,
                24.0,
                w!("en-US"),
            )
        }
        .unwrap();
        let text = "📚👩‍💻".encode_utf16().collect::<Vec<_>>();
        // SAFETY: text and format remain live for the layout creation.
        let layout = unsafe { factory.CreateTextLayout(&text, &format, 300.0, 80.0) }.unwrap();
        let primitives = capture_layout(
            &CaptureServices::new(&factory).unwrap(),
            &Fonts::default(),
            &layout,
            Vector2::default(),
            0xff000000,
        )
        .unwrap();
        let chromatic_layers = primitives
            .iter()
            .filter(|primitive| {
                if let TextPrimitive::Outline(outline) = primitive {
                    let r = outline.color as u8;
                    let g = (outline.color >> 8) as u8;
                    let b = (outline.color >> 16) as u8;
                    !outline.path.is_empty() && (r != g || g != b)
                } else {
                    false
                }
            })
            .count();
        assert!(
            chromatic_layers >= 2,
            "simulated color glyphs must not be flattened"
        );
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
