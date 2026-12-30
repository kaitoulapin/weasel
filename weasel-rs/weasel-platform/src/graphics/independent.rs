//! Remote rendering owns the same native text measurement and glyph capture as
//! the legacy path. It needs no candidate HWND or Direct3D11 swapchain.
use super::text::capture::{CaptureServices, Fonts, capture_layout};
use crate::graphics::{
    TextGraphics,
    icon::{StatusIcons, icon_pixels_from_factory},
    new_text_graphics,
};
use crate::render_diagnostics::DrawingDevice;
use weasel_core::{
    candidate::{
        chrome::FontSizes,
        frame::{CandidateFrame, make_candidate_frame},
        layout::Rect,
        position::{PanelPositionInput, position_panel},
        scene::{DrawKind, RenderScene, TextRole, build_render_scene},
    },
    render_backend::{D2dDevicePreference, VelloGpuBackend},
};
use weasel_ipc::render::wire::{self, FrameReady, Lease, RenderSnapshot};
use weasel_render::vello_backend::{GpuPresenter, Shadow, VelloGpu, VelloScene, wgpu};
use windows::Win32::{
    Graphics::{
        Direct2D::*,
        DirectWrite::*,
        Imaging::{CLSID_WICImagingFactory, IWICImagingFactory},
    },
    System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
};

pub use weasel_core::render_backend::RendererPriority;

mod connection;
mod d2d;
mod endpoint;
mod executor;
mod flexible_surface;
mod persistent;
mod window_host;
pub use crate::graphics::remote::model::{SnapshotInput, encode_snapshot};
use crate::graphics::remote::model::{checked_rect, model};
pub use endpoint::{
    endpoint_name, run_endpoint, run_fixture_endpoint, run_managed_endpoint,
    run_priority_fixture_endpoint, run_warm_fixture_endpoint,
};
mod worker;
pub use connection::serve;
pub use worker::RemoteWorker;

fn clipped(value: Rect, width: i32, height: i32) -> wire::Rect {
    wire::Rect {
        left: value.left.clamp(0, width),
        top: value.top.clamp(0, height),
        right: value.right.clamp(0, width),
        bottom: value.bottom.clamp(0, height),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RendererBackend {
    Direct2d(D2dDevicePreference),
    Vello(VelloGpuBackend),
}
impl RendererBackend {
    pub fn from_render_mode(mode: u8) -> Option<Self> {
        let (mode, _) = weasel_core::render_backend::decode_independent_mode(mode)?;
        match mode {
            1 => Some(Self::Direct2d(D2dDevicePreference::GpuFirst)),
            9 => Some(Self::Direct2d(D2dDevicePreference::CpuFirst)),
            2 => Some(Self::Vello(VelloGpuBackend::Auto)),
            3 => Some(Self::Vello(VelloGpuBackend::Dx12)),
            4 => Some(Self::Vello(VelloGpuBackend::Vulkan)),
            _ => None,
        }
    }
}
enum RenderDevice {
    Direct2d(d2d::OffscreenD2d),
    Vello(Box<VelloGpu>),
}
enum PreparedScene {
    Direct2d(RenderScene),
    Vello(Box<VelloScene>),
}
pub struct PreparedFrame {
    pub frame: Box<CandidateFrame>,
    pub metadata: FrameReady,
    scene: PreparedScene,
    scale: f32,
}
/// All fonts, GPU objects and capture services belong to the rendering thread.
pub struct IndependentRenderer {
    text: Box<TextGraphics>,
    geometry_factory: ID2D1Factory2,
    imaging_factory: IWICImagingFactory,
    icons: StatusIcons,
    fonts: Fonts,
    device: RenderDevice,
    drawing_device: Option<DrawingDevice>,
    last_dpi: Option<u32>,
    _sta: crate::process::Sta,
}
impl IndependentRenderer {
    pub fn new(backend: VelloGpuBackend) -> Result<Self, String> {
        Self::new_selected(RendererBackend::Vello(backend))
    }
    pub fn new_selected(backend: RendererBackend) -> Result<Self, String> {
        let sta = crate::process::Sta::new().map_err(|e| e.to_string())?;
        // SAFETY: new owned COM objects on the initialized rendering thread.
        let (geometry_factory, write_factory, imaging_factory) = unsafe {
            let geometry_factory =
                D2D1CreateFactory::<ID2D1Factory2>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
                    .map_err(|e| e.to_string())?;
            let write_factory = DWriteCreateFactory::<IDWriteFactory2>(DWRITE_FACTORY_TYPE_SHARED)
                .map_err(|e| e.to_string())?;
            let imaging_factory = CoCreateInstance::<_, IWICImagingFactory>(
                &CLSID_WICImagingFactory,
                None,
                CLSCTX_INPROC_SERVER,
            )
            .map_err(|e| e.to_string())?;
            (geometry_factory, write_factory, imaging_factory)
        };
        let mut text = new_text_graphics();
        text.replace_factory(Some(write_factory));
        let device = match backend {
            RendererBackend::Direct2d(preference) => RenderDevice::Direct2d(
                d2d::OffscreenD2d::new(&geometry_factory, &imaging_factory, preference)?,
            ),
            RendererBackend::Vello(backend) => {
                RenderDevice::Vello(Box::new(VelloGpu::new(backend)?))
            }
        };
        let drawing_device = match &device {
            RenderDevice::Direct2d(d2d) => d2d.drawing_device,
            RenderDevice::Vello(gpu) => DrawingDevice::from_vello(gpu.device_type()),
        };
        Ok(Self {
            text,
            geometry_factory,
            imaging_factory,
            icons: Default::default(),
            fonts: Default::default(),
            device,
            drawing_device,
            last_dpi: None,
            _sta: sta,
        })
    }
    pub(super) fn prewarm(&mut self) -> Result<(), String> {
        match &mut self.device {
            RenderDevice::Vello(gpu) => gpu.warm_up(),
            RenderDevice::Direct2d(_) => Ok(()),
        }
    }
    pub(super) fn trim_idle_direct2d(&mut self) {
        if let RenderDevice::Direct2d(d2d) = &mut self.device {
            d2d.trim_surfaces();
        }
    }
    pub(super) fn drawing_device(&self) -> Option<DrawingDevice> {
        self.drawing_device
    }
    pub fn actual_backend(&self) -> RendererBackend {
        match &self.device {
            RenderDevice::Direct2d(d2d) => RendererBackend::Direct2d(d2d.preference),
            RenderDevice::Vello(gpu) => RendererBackend::Vello(match gpu.backend() {
                wgpu::Backend::Dx12 => VelloGpuBackend::Dx12,
                wgpu::Backend::Vulkan => VelloGpuBackend::Vulkan,
                _ => VelloGpuBackend::Auto,
            }),
        }
    }
    pub fn prepare(
        &mut self,
        snapshot: &RenderSnapshot,
        lease: Lease,
    ) -> Result<Option<PreparedFrame>, String> {
        if !lease.valid() || lease.id != snapshot.id {
            return Err("snapshot and slot revision mismatch".into());
        }
        let (content, status, style) = model(snapshot)?;
        let work_area = checked_rect(snapshot.work_area)?;
        let caret = checked_rect(snapshot.anchor)?;
        let scale = snapshot.dpi as f32 / 96.0;
        let dpi_font = snapshot.dpi as f32 / 72.0;
        if self.last_dpi != Some(snapshot.dpi) {
            self.text.clear_cache();
            self.last_dpi = Some(snapshot.dpi);
        }
        self.text.configure_fonts(
            &style,
            &style,
            FontSizes {
                candidate: style.values.font_point,
                label: style.values.label_font_point,
                comment: style.values.comment_font_point,
            },
            dpi_font,
        );
        // The owner already measured and supplied immutable geometry. Do
        // not shape and lay out the same candidate strings a second time.
        // The standalone protocol still supports producer-side measurement.
        let layout = if let Some(layout) = snapshot
            .host_layout
            .as_ref()
            .filter(|_| snapshot.owner_presentation)
        {
            crate::graphics::remote::model::decode_layout(layout, content.candidates.len())?
        } else {
            // SAFETY: query a system metric for the explicit physical monitor DPI.
            let icon_size = unsafe {
                windows_sys::Win32::UI::HiDpi::GetSystemMetricsForDpi(
                    windows_sys::Win32::UI::WindowsAndMessaging::SM_CXICON,
                    snapshot.dpi,
                )
            };
            self.text.build_layout_owned(
                &content,
                &status,
                &style,
                &style,
                &crate::graphics::bridge::LayoutSettings {
                    work_area,
                    factory: 0,
                    dpi_font,
                    dpi_layout: scale,
                    icon_size,
                },
                Some(&self.geometry_factory),
            )
        };
        let size = layout.size;
        let frame = make_candidate_frame(
            content,
            status,
            style,
            layout,
            lease.id.unwrap().revision,
            scale,
            false,
        );
        if frame.hidden() || size.width <= 0 || size.height <= 0 {
            return Ok(None);
        }
        let width = size.width as u32;
        let height = size.height as u32;
        if width > 8192
            || height > 8192
            || u64::from(width) * u64::from(height) * 4 > wire::MAX_SURFACE_BYTES
        {
            return Err("candidate surface exceeds limit".into());
        }
        let placement = position_panel(
            &frame,
            &PanelPositionInput {
                caret,
                work_area,
                window: size,
                dpi_scale: scale,
                adjust: true,
                sticky: false,
                reversed: snapshot.reversed,
            },
        );
        let reversed = if snapshot.owner_presentation {
            snapshot.reversed
        } else {
            placement.reversed
        };
        let presentation = frame.presentation(reversed);
        let hover = snapshot
            .pointer
            .and_then(|p| {
                presentation
                    .hits
                    .iter()
                    .position(|r| p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom)
            })
            .map_or(-1, |v| v as i32);
        let scene = build_render_scene(
            &frame,
            reversed,
            hover,
            if snapshot.owner_presentation {
                snapshot.bar_scale.clamp(0.0, 1.0)
            } else {
                1.0
            },
        );
        let output = if matches!(self.device, RenderDevice::Vello(_)) {
            let mut output = VelloScene::default();
            let factory = self
                .text
                .factory_ref()
                .ok_or("missing DirectWrite factory")?;
            let services = CaptureServices::new(factory).map_err(|e| e.to_string())?;
            let style = frame.style();
            let shadow = Shadow {
                offset_x: (style.values.shadow_offset_x as f32 * scale) as i32,
                offset_y: (style.values.shadow_offset_y as f32 * scale) as i32,
                blur: style.values.shadow_radius as f32 * scale,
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
                        let index = match command.text_role {
                            TextRole::Preedit => 0,
                            TextRole::Label => 2,
                            TextRole::Comment => 3,
                            _ => 1,
                        };
                        let Some(format) = self.text.active_format(index) else {
                            continue;
                        };
                        let (layout, origin) = crate::graphics::text::prepare_draw_layout(
                            factory,
                            format,
                            &command.text,
                            command.rect,
                            scene.direction,
                        )
                        .map_err(|e| e.to_string())?;
                        for primitive in
                            capture_layout(&services, &self.fonts, &layout, origin, command.color)
                                .map_err(|e| e.to_string())?
                        {
                            output.text(primitive);
                        }
                    }
                    DrawKind::Icon => {
                        let (icon, _) = self.icons.resolve(command.icon, style);
                        if icon == 0 {
                            return Err("status icon resource unavailable in renderer".into());
                        }
                        let (w, h, pixels) = icon_pixels_from_factory(&self.imaging_factory, icon)
                            .map_err(|e| e.to_string())?;
                        output.bgra_image(command.rect, w, h, pixels);
                    }
                    _ => {}
                }
            }
            PreparedScene::Vello(Box::new(output))
        } else {
            PreparedScene::Direct2d(scene)
        };
        let actual = self.actual_backend();
        let metadata = FrameReady {
            lease: Some(lease),
            width,
            height,
            stride: if matches!(actual, RendererBackend::Direct2d(_)) {
                width * 4
            } else {
                0
            },
            candidate_hits: presentation
                .hits
                .iter()
                .copied()
                .map(|r| clipped(r, size.width, size.height))
                .collect(),
            previous_page: Some(clipped(presentation.previous_page, size.width, size.height)),
            next_page: Some(clipped(presentation.next_page, size.width, size.height)),
            actual_renderer: if matches!(actual, RendererBackend::Direct2d(_)) {
                wire::RendererKind::Direct2d
            } else {
                wire::RendererKind::Vello
            } as i32,
            actual_gpu: match actual {
                RendererBackend::Vello(VelloGpuBackend::Dx12) => wire::GpuApi::Dx12,
                RendererBackend::Vello(VelloGpuBackend::Vulkan) => wire::GpuApi::Vulkan,
                _ => wire::GpuApi::Auto,
            } as i32,
            suggested_origin: Some(wire::Point {
                x: placement.origin.x,
                y: placement.origin.y,
            }),
        };
        if !metadata.valid() {
            return Err("invalid measured frame".into());
        }
        Ok(Some(PreparedFrame {
            frame,
            metadata,
            scene: output,
            scale,
        }))
    }
    /// Compatibility path uses premultiplied BGRA; the caller provides the
    /// mapped slot and only publishes the frame after the copy completes.
    pub fn render_bgra(&mut self, frame: &mut PreparedFrame) -> Result<Vec<u8>, String> {
        let (w, h) = (frame.metadata.width, frame.metadata.height);
        let pixels = match (&mut self.device, &frame.scene) {
            (RenderDevice::Vello(gpu), PreparedScene::Vello(scene)) => gpu.render(scene, w, h)?,
            (RenderDevice::Direct2d(d2d), PreparedScene::Direct2d(scene)) => d2d.render(
                &self.text,
                &mut self.icons,
                scene,
                frame.frame.style(),
                frame.scale,
                (w, h),
            )?,
            _ => return Err("renderer and scene mismatch".into()),
        };
        frame.metadata.stride = w * 4;
        Ok(pixels)
    }
    /// # Safety
    /// The composition handle is an authenticated live kernel handle and
    /// remains alive for the exclusive target lifetime.
    unsafe fn open_d2d_surface(
        &self,
        handle: *mut std::ffi::c_void,
        width: u32,
        height: u32,
    ) -> Result<d2d::CompositionTarget, String> {
        let RenderDevice::Direct2d(device) = &self.device else {
            return Err("D2D surface requires Direct2D renderer".into());
        };
        // SAFETY: forwarded authenticated handle with the same lifetime contract.
        unsafe { device.open_composition(handle, width, height) }
    }
    fn present_d2d(
        &mut self,
        target: &mut d2d::CompositionTarget,
        frame: &PreparedFrame,
    ) -> Result<(), String> {
        let RenderDevice::Direct2d(device) = &mut self.device else {
            return Err("composition requires Direct2D device".into());
        };
        device.present_composition(target, &self.text, &mut self.icons, frame)
    }
    fn open_flexible(
        &self,
        handle: &std::os::windows::io::OwnedHandle,
        capacity: (u32, u32),
    ) -> Result<flexible_surface::FlexibleSurface, String> {
        let RenderDevice::Direct2d(device) = &self.device else {
            return Err("D2D surface requires Direct2D".into());
        };
        device.open_flexible(handle, capacity)
    }
    fn present_flexible(
        &mut self,
        target: &mut flexible_surface::FlexibleSurface,
        frame: &PreparedFrame,
    ) -> Result<(), String> {
        let RenderDevice::Direct2d(device) = &mut self.device else {
            return Err("D2D surface requires Direct2D".into());
        };
        device.present_flexible(target, &self.text, &mut self.icons, frame)
    }
    fn present_retained(
        &mut self,
        target: &mut GpuPresenter,
        frame: &PreparedFrame,
        capacity: (u32, u32),
    ) -> Result<(), String> {
        let (RenderDevice::Vello(gpu), PreparedScene::Vello(scene)) =
            (&mut self.device, &frame.scene)
        else {
            return Err("DX12 surface requires Vello".into());
        };
        target.draw_retained(
            gpu,
            scene,
            (frame.metadata.width, frame.metadata.height),
            capacity,
        )
    }
    /// # Safety
    /// The handle is an authenticated duplicated DirectComposition kernel
    /// surface valid in this process and must outlive the returned presenter.
    pub unsafe fn open_surface(
        &self,
        handle: *mut std::ffi::c_void,
        width: u32,
        height: u32,
    ) -> Result<GpuPresenter, String> {
        let RenderDevice::Vello(gpu) = &self.device else {
            return Err("DX12 surface requires Vello".into());
        };
        if gpu.backend() != wgpu::Backend::Dx12 {
            return Err("DX12 surface requires DX12".into());
        }
        // SAFETY: caller guarantees a live composition handle and its lifetime.
        let surface = unsafe {
            gpu.instance()
                .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::SurfaceHandle(handle))
        }
        .map_err(|e| e.to_string())?;
        GpuPresenter::new(gpu, surface, width, height)
    }
    pub fn wait_for_gpu(&self, timeout: std::time::Duration) -> Result<(), String> {
        match &self.device {
            RenderDevice::Vello(gpu) => gpu.wait_for_idle(timeout),
            RenderDevice::Direct2d(_) => Ok(()),
        }
    }
    pub fn present(
        &mut self,
        target: &mut GpuPresenter,
        frame: &PreparedFrame,
    ) -> Result<(), String> {
        let (RenderDevice::Vello(gpu), PreparedScene::Vello(scene)) =
            (&mut self.device, &frame.scene)
        else {
            return Err("composition requires Vello scene".into());
        };
        target.draw(gpu, scene, frame.metadata.width, frame.metadata.height)
    }
}

#[cfg(all(test, feature = "vello-gpu"))]
mod benchmark;
