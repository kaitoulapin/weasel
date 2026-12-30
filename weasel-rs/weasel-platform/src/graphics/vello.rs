use super::text::capture::{CaptureServices, Fonts, capture_layout};
use super::{
    TextGraphics, VelloGpuBackend, WindowGraphics, WindowResources,
    bridge::{RenderInputs, RenderOutcome, RenderStage},
};
use crate::render_diagnostics::{self, DrawingDevice, RenderStatusKind};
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

pub(super) enum VelloTarget {
    Local,
    #[cfg(feature = "graphics")]
    Owned(Option<isize>),
}
struct PresentationFailure {
    local: String,
    owned: String,
}

pub(super) struct VelloState {
    backend: VelloGpuBackend,
    actual_api: wgpu::Backend,
    drawing_device: Option<DrawingDevice>,
    presentation: Option<CompositionPresenter>,
    native: Option<NativePresenter>,
    algorithm: &'static str,
    owned_detail: String,
    presentation_failure: Option<PresentationFailure>,
    gpu: VelloGpu,
    fonts: Fonts,
}
impl VelloState {
    fn new(backend: VelloGpuBackend) -> std::result::Result<Self, String> {
        let gpu = VelloGpu::new(backend)?;
        let actual_api = gpu.backend();
        let algorithm = weasel_render::vello_backend::algorithm_name();
        Ok(Self {
            backend,
            actual_api,
            drawing_device: DrawingDevice::from_vello(gpu.device_type()),
            presentation: None,
            native: None,
            algorithm,
            owned_detail: format!("{algorithm}; Renderer-owned HWND"),
            presentation_failure: None,
            gpu,
            fonts: Fonts::default(),
        })
    }
    #[cfg(test)]
    pub(super) fn drawing_device(&self) -> Option<DrawingDevice> {
        self.drawing_device
    }
    fn save_presentation_failure(&mut self, error: &str) {
        self.presentation_failure = Some(PresentationFailure {
            local: format!("{}; {error}", self.algorithm),
            owned: format!("{}; {error}", self.owned_detail),
        });
    }
    fn detail(&self, owned: bool, readback: bool) -> &str {
        if readback && let Some(failure) = &self.presentation_failure {
            if owned {
                &failure.owned
            } else {
                &failure.local
            }
        } else if owned {
            &self.owned_detail
        } else {
            self.algorithm
        }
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
/// A renderer-owned ordinary HWND with full DWM glass. This is native Vulkan
/// WSI, rather than external-memory interop or a CPU copy.
struct NativePresenter {
    hwnd: isize,
    surface: GpuPresenter,
}
impl NativePresenter {
    fn new(gpu: &VelloGpu, hwnd: isize, width: u32, height: u32) -> Result<Self, String> {
        use std::num::NonZeroIsize;
        use wgpu::rwh::{
            RawDisplayHandle, RawWindowHandle, Win32WindowHandle, WindowsDisplayHandle,
        };
        if !crate::window::is_current_thread_window(hwnd) {
            return Err("Invalid Vulkan presentation HWND".into());
        }
        let mut raw = Win32WindowHandle::new(NonZeroIsize::new(hwnd).ok_or("Missing HWND")?);
        // SAFETY: borrowed module identity, not an owned or leased module.
        raw.hinstance = NonZeroIsize::new(unsafe {
            windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null())
        } as isize);
        // SAFETY: the private renderer host keeps this HWND alive until its
        // graphics owner has dropped the surface. No raw Vulkan objects escape.
        let surface = unsafe {
            gpu.instance()
                .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                    raw_display_handle: Some(
                        RawDisplayHandle::Windows(WindowsDisplayHandle::new()),
                    ),
                    raw_window_handle: RawWindowHandle::Win32(raw),
                })
        }
        .map_err(|e| e.to_string())?;
        Ok(Self {
            hwnd,
            surface: GpuPresenter::new_inherited_alpha(gpu, surface, width, height)?,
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
    pub(super) fn native_vulkan_presented(&self) -> bool {
        self.vello
            .as_ref()
            .is_some_and(|state| state.native.is_some())
    }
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
        unsafe {
            self.draw_scene_vello_window(text, scene, style, inputs, backend, VelloTarget::Local)
        }
    }
    pub(super) unsafe fn draw_scene_vello_window(
        &mut self,
        text: &TextGraphics,
        scene: &RenderScene,
        style: &Style,
        inputs: &RenderInputs,
        backend: VelloGpuBackend,
        target: VelloTarget,
    ) -> RenderOutcome {
        let (native_hwnd, report) = match target {
            VelloTarget::Local => (None, true),
            #[cfg(feature = "graphics")]
            VelloTarget::Owned(hwnd) => (hwnd, false),
        };
        // SAFETY: the caller owns formats and the optional same-thread HWND.
        match unsafe { self.vello_frame(text, scene, style, inputs, backend, native_hwnd) } {
            Ok(hr) => {
                if hr >= 0 {
                    if report {
                        self.report_vello_presentation(false);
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
    pub(super) fn report_vello_presentation(&self, owned: bool) {
        let Some(state) = &self.vello else {
            return;
        };
        let direct = self
            .resources
            .as_ref()
            .is_some_and(|window| window.vello_root);
        let (kind, readback) = match state.actual_api {
            wgpu::Backend::Dx12 if direct => (RenderStatusKind::VelloDx12Composition, false),
            wgpu::Backend::Dx12 => (RenderStatusKind::VelloDx12Readback, true),
            wgpu::Backend::Vulkan if state.native.is_some() => {
                (RenderStatusKind::VelloVulkanComposition, false)
            }
            wgpu::Backend::Vulkan => (RenderStatusKind::VelloVulkanReadback, true),
            _ => {
                render_diagnostics::failed("unexpected Vello GPU API");
                return;
            }
        };
        // Details are allocated only on device construction or a fallback transition.
        render_diagnostics::presented(kind, state.drawing_device, state.detail(owned, readback));
    }

    unsafe fn vello_frame(
        &mut self,
        text: &TextGraphics,
        scene: &RenderScene,
        style: &Style,
        inputs: &RenderInputs,
        backend: VelloGpuBackend,
        native_hwnd: Option<isize>,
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
        // Renderer owns an ordinary glass HWND in addition to its hidden
        // compatibility target. Vulkan can present directly via Inherit alpha.
        if state.actual_api == wgpu::Backend::Vulkan {
            if let Some(hwnd) =
                native_hwnd.filter(|_| native_target && state.presentation_failure.is_none())
            {
                let first = state.native.is_none();
                let direct = (|| -> Result<(), String> {
                    if !state
                        .native
                        .as_ref()
                        .is_some_and(|presenter| presenter.hwnd == hwnd)
                    {
                        state.native = Some(NativePresenter::new(
                            &state.gpu,
                            hwnd,
                            size.width,
                            size.height,
                        )?);
                    }
                    let target = state
                        .native
                        .as_mut()
                        .ok_or("Missing native Vulkan presenter")?;
                    target
                        .surface
                        .draw(&mut state.gpu, &output, size.width, size.height)
                })();
                match direct {
                    Ok(()) => {
                        if first {
                            eprintln!("Vello Vulkan: GPU-only native WSI presentation");
                        }
                        return Ok(0);
                    }
                    Err(error) => {
                        state.native = None;
                        state.save_presentation_failure(&error);
                        eprintln!("Vulkan native presentation unavailable: {error}");
                        if cfg!(test)
                            && std::env::var_os("WEASEL_RENDER_TEST_VULKAN_NATIVE").is_some()
                        {
                            return Err(error);
                        }
                    }
                }
            } else {
                state.native = None;
            }
        }
        // DX12 retains the existing DirectComposition visual path.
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
                    state.save_presentation_failure(&error);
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
        if state.actual_api == wgpu::Backend::Vulkan
            && cfg!(test)
            && std::env::var_os("WEASEL_RENDER_TEST_VULKAN_NATIVE").is_some()
        {
            return Err("Native Vulkan presentation was not exercised".into());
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
