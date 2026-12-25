use super::{
    TextGraphics, VelloGpuBackend, WindowGraphics,
    bridge::{RenderInputs, RenderOutcome, RenderStage},
};
use std::ffi::c_void;
use weasel_core::{
    Style,
    candidate::scene::{DrawKind, RenderScene, TextRole},
};
use weasel_render::vello_backend::{Shadow, VelloGpu, VelloScene};
use windows::{
    Win32::{
        Foundation::E_FAIL,
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::IDWriteTextFormat1,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
        },
    },
    core::Interface,
};
mod text_capture;
use text_capture::{CaptureServices, Fonts, capture_layout};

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
            fonts: Fonts::default(),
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
        let services = CaptureServices::new(factory).map_err(|e| e.to_string())?;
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
                    let raw = address as *mut c_void;
                    // SAFETY: the caller owns this format until the frame returns.
                    let format = unsafe { IDWriteTextFormat1::from_raw_borrowed(&raw) }
                        .ok_or("Missing text format")?;
                    let (layout, origin) = super::text::prepare_draw_layout(
                        factory,
                        format,
                        &command.text,
                        command.rect,
                        scene.direction,
                    )
                    .map_err(|e| e.to_string())?;
                    for primitive in
                        capture_layout(&services, &state.fonts, &layout, origin, command.color)
                            .map_err(|e| e.to_string())?
                    {
                        output.text(primitive);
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
