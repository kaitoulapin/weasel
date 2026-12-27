use super::{
    TextGraphics, VelloGpuBackend, WindowGraphics, WindowResources,
    bridge::{RenderInputs, RenderOutcome, RenderStage},
};
use crate::render_diagnostics::{self, RenderStatusKind};
use std::ffi::c_void;
use weasel_core::{
    Style,
    candidate::scene::{DrawKind, RenderScene, TextRole},
};
use weasel_render::vello_backend::{GpuPresenter, Shadow, VelloGpu, VelloScene, wgpu};
use windows::{
    Win32::{
        Foundation::E_FAIL,
        Graphics::{
            Direct2D::{Common::*, *},
            DirectComposition::IDCompositionVisual,
            DirectWrite::IDWriteTextFormat1,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
        },
    },
    core::Interface,
};
#[cfg(feature = "independent-renderer")]
pub mod independent;
mod text_capture;
use text_capture::{CaptureServices, Fonts, capture_layout};

pub(super) struct VelloState {
    backend: VelloGpuBackend,
    actual_api: wgpu::Backend,
    presentation: Option<CompositionPresenter>,
    presentation_failure: Option<String>,
    gpu: VelloGpu,
    fonts: Fonts,
}
impl VelloState {
    fn new(backend: VelloGpuBackend) -> std::result::Result<Self, String> {
        let gpu = VelloGpu::new(backend)?;
        let actual_api = gpu.backend();
        Ok(Self {
            backend,
            actual_api,
            presentation: None,
            presentation_failure: None,
            gpu,
            fonts: Fonts::default(),
        })
    }
}
/// The surface owns its swapchain and keeps the visual alive. The original
/// D2D visual stays available; switching roots is transactional on this UI thread.
struct CompositionPresenter {
    surface: GpuPresenter,
    visual: IDCompositionVisual,
}
impl CompositionPresenter {
    fn new(
        gpu: &VelloGpu,
        window: &WindowResources,
        width: u32,
        height: u32,
    ) -> Result<Self, String> {
        // SAFETY: CreateVisual returns an owned COM interface on the host's apartment.
        let visual = unsafe { window.composition.CreateVisual() }.map_err(|e| e.to_string())?;
        // SAFETY: wgpu's public CompositionVisual target increments the COM
        // reference count. The owning interface here also lives until the surface drops.
        let surface = unsafe {
            gpu.instance()
                .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::CompositionVisual(
                    visual.as_raw(),
                ))
        }
        .map_err(|e| e.to_string())?;
        Ok(Self {
            surface: GpuPresenter::new(gpu, surface, width, height)?,
            visual,
        })
    }
}
impl WindowResources {
    fn restore_native_root(&mut self) -> windows::core::Result<()> {
        if self.vello_root {
            // SAFETY: both roots and composition target belong to this apartment.
            unsafe {
                self.target.SetRoot(&self.visual)?;
                self.composition.Commit()?;
            }
            self.vello_root = false;
        }
        Ok(())
    }
    fn uses_native_back_buffer(&self, target: &ID2D1Bitmap1) -> bool {
        self.buffer
            .as_ref()
            .is_some_and(|buffer| &buffer.bitmap == target)
    }
}
impl WindowGraphics {
    #[cfg(feature = "independent-renderer")]
    pub(super) fn prewarm_vello(&mut self, backend: VelloGpuBackend) -> Result<(), String> {
        let mut state = VelloState::new(backend)?;
        state.gpu.warm_up()?;
        self.vello = Some(state);
        Ok(())
    }
    pub(super) fn restore_native_presentation(&mut self) -> windows::core::Result<()> {
        if let Some(window) = &mut self.resources {
            window.restore_native_root()?;
        }
        Ok(())
    }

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
            Ok(hr) => {
                if hr >= 0 {
                    if let Some(state) = &self.vello {
                        let direct = self
                            .resources
                            .as_ref()
                            .is_some_and(|window| window.vello_root);
                        match state.actual_api {
                            wgpu::Backend::Dx12 if direct => {
                                render_diagnostics::vello(
                                    RenderStatusKind::VelloDx12Composition,
                                    weasel_render::vello_backend::algorithm_name(),
                                );
                            }
                            wgpu::Backend::Dx12 => {
                                render_diagnostics::vello(
                                    RenderStatusKind::VelloDx12Readback,
                                    state.presentation_failure.as_deref().unwrap_or(""),
                                );
                            }
                            wgpu::Backend::Vulkan => {
                                render_diagnostics::vello(
                                    RenderStatusKind::VelloVulkanReadback,
                                    weasel_render::vello_backend::algorithm_name(),
                                );
                            }
                            _ => render_diagnostics::failed("unexpected Vello GPU API"),
                        }
                    }
                } else {
                    render_diagnostics::vello_failed(&format!("Vello Present HRESULT {hr:#x}"));
                }
                RenderOutcome {
                    hr,
                    stage: RenderStage::Present,
                }
            }
            Err(error) => {
                eprintln!("Vello experiment: {error}");
                render_diagnostics::vello_failed(&error);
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
            self.restore_native_presentation()
                .map_err(|e| e.to_string())?;
            self.vello = None;
            self.vello = Some(VelloState::new(backend)?);
        }
        let state = self.vello.as_mut().ok_or("Missing Vello state")?;
        let window = self
            .resources
            .as_mut()
            .ok_or("Missing D2D presentation host")?;
        // SAFETY: the existing target is a live device bitmap; offscreen fixtures also
        // set this target explicitly.
        let target = unsafe { window.context.GetTarget() }
            .and_then(|i| i.cast::<ID2D1Bitmap1>())
            .map_err(|e| e.to_string())?;
        // SAFETY: the live target bitmap belongs to this graphics context.
        let size = unsafe { target.GetPixelSize() };
        let native_target = window.uses_native_back_buffer(&target);
        drop(target);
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
        // Vulkan Win32 surfaces cannot be bound to a DirectComposition visual.
        // Keep the tested CPU bridge for Vulkan and explicit offscreen captures.
        if native_target
            && state.actual_api == wgpu::Backend::Dx12
            && state.presentation_failure.is_none()
        {
            let direct = (|| -> Result<(), String> {
                if state.presentation.is_none() {
                    state.presentation = Some(CompositionPresenter::new(
                        &state.gpu,
                        window,
                        size.width,
                        size.height,
                    )?);
                }
                let presenter = state
                    .presentation
                    .as_mut()
                    .ok_or("Missing GPU presentation")?;
                presenter
                    .surface
                    .draw(&mut state.gpu, &output, size.width, size.height)?;
                if !window.vello_root {
                    // SAFETY: first frame was submitted; the root and visual are
                    // live on the same UI thread. Commit publishes the root change.
                    unsafe {
                        window
                            .target
                            .SetRoot(&presenter.visual)
                            .map_err(|e| e.to_string())?;
                        // Mark before Commit so a failed commit also restores the root.
                        window.vello_root = true;
                        window.composition.Commit().map_err(|e| e.to_string())?;
                    }
                    eprintln!("Vello DX12: GPU-only composition presentation");
                }
                Ok(())
            })();
            match direct {
                Ok(()) => return Ok(0),
                Err(error) => {
                    window.restore_native_root().map_err(|e| e.to_string())?;
                    state.presentation = None;
                    state.presentation_failure = Some(error.clone());
                    eprintln!("Vello direct presentation unavailable: {error}");
                    if std::env::var_os("WEASEL_RENDER_TEST_DIRECT_PRESENT").is_some() {
                        return Err(error);
                    }
                }
            }
        }
        if state.actual_api == wgpu::Backend::Dx12
            && std::env::var_os("WEASEL_RENDER_TEST_DIRECT_PRESENT").is_some()
        {
            return Err("DX12 direct presentation was not exercised".into());
        }
        window.restore_native_root().map_err(|e| e.to_string())?;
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
        let context = window.context.clone();
        if !self.begin_draw() {
            return Err("BeginDraw failed".into());
        }
        // SAFETY: the target and bitmap share the same device; BeginDraw succeeded.
        unsafe {
            let target: &ID2D1RenderTarget = &context;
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
