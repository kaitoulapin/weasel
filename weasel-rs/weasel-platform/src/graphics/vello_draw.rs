use super::{
    TextGraphics, VelloGpuBackend, WindowGraphics,
    bridge::{RenderInputs, RenderOutcome, RenderStage},
};
use std::{
    collections::VecDeque,
    ffi::c_void,
    sync::{Arc, Mutex},
};
use weasel_core::{
    Style,
    candidate::scene::{DrawKind, RenderScene, TextDirection, TextRole},
};
use weasel_render::vello_backend::{
    Affine, Blob, FontData, Glyph, GlyphRun, Shadow, VelloGpu, VelloScene,
};
use windows::{
    Win32::{
        Foundation::{E_FAIL, E_NOTIMPL, E_POINTER},
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
        },
    },
    core::{BOOL, Error, IUnknown, Interface, Ref, Result, implement},
};

type Fonts = Arc<Mutex<VecDeque<(IDWriteFontFace, FontData)>>>;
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
#[implement(IDWriteTextRenderer)]
struct Capture {
    fonts: Fonts,
    runs: Arc<Mutex<Vec<GlyphRun>>>,
    color: u32,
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
        _: DWRITE_MEASURING_MODE,
        run: *const DWRITE_GLYPH_RUN,
        _: *const DWRITE_GLYPH_RUN_DESCRIPTION,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        // SAFETY: DirectWrite borrows the run and arrays only for this call.
        let run = unsafe { run.as_ref() }.ok_or_else(|| Error::from_hresult(E_POINTER))?;
        let n = run.glyphCount as usize;
        if n == 0 {
            return Ok(());
        }
        if run.glyphIndices.is_null() || run.glyphAdvances.is_null() {
            return Err(E_POINTER.into());
        }
        let face = run
            .fontFace
            .as_ref()
            .ok_or_else(|| Error::from_hresult(E_POINTER))?;
        let font = font_data(face, &self.fonts)?;
        // SAFETY: the non-null glyph indices contain n entries until the callback returns.
        let ids = unsafe { std::slice::from_raw_parts(run.glyphIndices, n) };
        // SAFETY: DirectWrite provides n advances aligned with the indices.
        let advances = unsafe { std::slice::from_raw_parts(run.glyphAdvances, n) };
        let offsets = (!run.glyphOffsets.is_null()).then(|| {
            // SAFETY: the optional offset array has n entries when non-null.
            unsafe { std::slice::from_raw_parts(run.glyphOffsets, n) }
        });
        let sign = if run.bidiLevel % 2 == 1 { -1.0 } else { 1.0 };
        let mut pen = 0.0;
        let mut glyphs = Vec::with_capacity(n);
        for (i, &id) in ids.iter().enumerate() {
            let offset = offsets.map(|o| o[i]).unwrap_or_default();
            if sign < 0.0 {
                pen -= advances[i];
            }
            glyphs.push(Glyph {
                id: u32::from(id),
                x: pen + sign * offset.advanceOffset,
                y: -offset.ascenderOffset,
            });
            if sign > 0.0 {
                pen += advances[i];
            }
        }
        self.runs
            .lock()
            .map_err(|_| Error::from_hresult(E_FAIL))?
            .push(GlyphRun {
                font,
                size: run.fontEmSize,
                transform: Affine::translate((x as f64, y as f64)),
                glyph_transform: None,
                glyphs,
                color: self.color,
            });
        Ok(())
    }
    fn DrawUnderline(
        &self,
        _: *const c_void,
        _: f32,
        _: f32,
        _: *const DWRITE_UNDERLINE,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn DrawStrikethrough(
        &self,
        _: *const c_void,
        _: f32,
        _: f32,
        _: *const DWRITE_STRIKETHROUGH,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        Err(E_NOTIMPL.into())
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
pub(super) struct VelloState {
    backend: VelloGpuBackend,
    gpu: VelloGpu,
    fonts: Fonts,
}
impl VelloState {
    fn new(backend: VelloGpuBackend) -> std::result::Result<Self, String> {
        Ok(Self {
            backend,
            gpu: VelloGpu::new(backend)?,
            fonts: Arc::default(),
        })
    }
}
impl WindowGraphics {
    pub(super) unsafe fn draw_scene_vello(
        &mut self,
        text: &TextGraphics,
        scene: &RenderScene,
        style: &Style,
        inputs: &RenderInputs,
        backend: VelloGpuBackend,
    ) -> RenderOutcome {
        // SAFETY: identical synchronous text-format borrows to the native D2D path.
        match unsafe { self.vello_frame(text, scene, style, inputs, backend) } {
            Ok(hr) => RenderOutcome {
                hr,
                stage: RenderStage::Present,
            },
            Err(error) => {
                eprintln!("Vello experiment: {error}");
                RenderOutcome {
                    hr: E_FAIL.0,
                    stage: RenderStage::Begin,
                }
            }
        }
    }
    unsafe fn vello_frame(
        &mut self,
        text: &TextGraphics,
        scene: &RenderScene,
        style: &Style,
        inputs: &RenderInputs,
        backend: VelloGpuBackend,
    ) -> std::result::Result<i32, String> {
        if !self
            .vello
            .as_ref()
            .is_some_and(|state| state.backend == backend)
        {
            // Drop the old GPU owner before initializing a different API.
            self.vello = None;
            self.vello = Some(VelloState::new(backend)?);
        }
        let state = self.vello.as_mut().ok_or("Missing Vello state")?;
        let window = self
            .resources
            .as_ref()
            .ok_or("Missing D2D presentation host")?;
        // SAFETY: the existing target is a live device bitmap; offscreen fixtures also
        // set this target explicitly.
        let size = unsafe { window.context.GetTarget() }
            .and_then(|i| i.cast::<ID2D1Bitmap1>())
            .map_err(|e| e.to_string())
            .map(|b| unsafe { b.GetPixelSize() })?;
        let factory = text.factory_ref().ok_or("Missing DirectWrite factory")?;
        let mut output = VelloScene::default();
        let shadow = Shadow {
            offset_x: inputs.shadow_x,
            offset_y: inputs.shadow_y,
            blur: inputs.blur_radius,
        };
        for command in &scene.commands {
            match command.kind {
                DrawKind::Fill | DrawKind::Stroke | DrawKind::Shadow => {
                    output.geometry(command, &shadow)
                }
                DrawKind::Text => {
                    if command.color >> 24 == 0 || command.text.is_empty() {
                        continue;
                    }
                    let address = match command.text_role {
                        TextRole::Preedit => inputs.preedit,
                        TextRole::Label => inputs.label,
                        TextRole::Comment => inputs.comment,
                        _ => inputs.candidate,
                    };
                    if address == 0 {
                        continue;
                    }
                    // Vertical-list mode uses horizontal glyphs. True vertical writing
                    // requires an orientation-aware IDWriteTextRenderer1 implementation.
                    if matches!(
                        scene.direction,
                        TextDirection::VerticalLtr | TextDirection::VerticalRtl
                    ) {
                        return Err("Vertical writing not supported by this prototype".into());
                    }
                    let raw = address as *mut c_void;
                    // SAFETY: the caller owns this format until the frame returns.
                    let format = unsafe { IDWriteTextFormat1::from_raw_borrowed(&raw) }
                        .ok_or("Missing text format")?;
                    let rect = command.rect;
                    let layout = super::text::create_layout(
                        factory,
                        format,
                        &command.text,
                        (rect.right - rect.left) as f32,
                        (rect.bottom - rect.top) as f32,
                    )
                    .map_err(|e| e.to_string())?;
                    let mut x = rect.left as f32;
                    // SAFETY: the layout is owned by this frame and used on its creating thread.
                    unsafe {
                        layout
                            .SetReadingDirection(DWRITE_READING_DIRECTION_LEFT_TO_RIGHT)
                            .map_err(|e| e.to_string())?;
                        layout
                            .SetFlowDirection(DWRITE_FLOW_DIRECTION_TOP_TO_BOTTOM)
                            .map_err(|e| e.to_string())?;
                        if scene.direction != TextDirection::Horizontal {
                            x += layout
                                .GetOverhangMetrics()
                                .unwrap_or_default()
                                .left
                                .max(0.0);
                        }
                    }
                    let runs = Arc::new(Mutex::new(Vec::new()));
                    let renderer: IDWriteTextRenderer = Capture {
                        fonts: state.fonts.clone(),
                        runs: runs.clone(),
                        color: command.color,
                    }
                    .into();
                    // SAFETY: the layout and renderer outlive the synchronous callbacks.
                    unsafe { layout.Draw(None, &renderer, x, rect.top as f32) }
                        .map_err(|e| e.to_string())?;
                    for run in runs.lock().map_err(|_| "Glyph capture poisoned")?.drain(..) {
                        output.glyphs(run);
                    }
                }
                DrawKind::Icon => {
                    let (icon, _) = self.icons.resolve(command.icon, style);
                    if icon != 0 {
                        let (w, h, pixels) = window.icon_pixels(icon).map_err(|e| e.to_string())?;
                        output.bgra_image(command.rect, w, h, pixels);
                    }
                }
                _ => {}
            }
        }
        let pixels = state.gpu.render(&output, size.width, size.height)?;
        // SAFETY: correctly sized premultiplied BGRA is copied synchronously;
        // D2D only presents the final Vello image, not its text or geometry.
        let bitmap = unsafe {
            window.context.CreateBitmap(
                size,
                Some(pixels.as_ptr().cast()),
                size.width * 4,
                &D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    ..Default::default()
                },
            )
        }
        .map_err(|e| e.to_string())?;
        if !self.begin_draw() {
            return Err("BeginDraw failed".into());
        }
        // SAFETY: the target and bitmap share the same device; BeginDraw succeeded.
        unsafe {
            let target: &ID2D1RenderTarget = &window.context;
            target.DrawBitmap(
                &bitmap,
                None,
                1.0,
                D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                None,
            );
        }
        let hr = self.end_draw();
        if hr < 0 {
            return Err(format!("EndDraw HRESULT {hr:#x}"));
        }
        Ok(self.present())
    }
}
