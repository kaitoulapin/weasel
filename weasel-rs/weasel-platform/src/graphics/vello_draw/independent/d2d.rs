//! HWND-free Direct2D executor, using the selected Direct3D device preference and
//! the same drawing primitives as the legacy candidate window. Supports both
//! premultiplied BGRA copy output and an experimental direct composition slot.
use crate::graphics::{
    BackBuffer, D2dDrawing, TextGraphics, bridge::FillSettings, create_independent_direct3d_device,
    icon::StatusIcons,
};
use weasel_core::{
    Style,
    candidate::scene::{DrawKind, RenderScene, TextRole},
};
use windows::{
    Win32::{
        Foundation::HANDLE,
        Graphics::{
            Direct2D::{Common::*, *},
            Direct3D11::ID3D11Device,
            Dxgi::{Common::*, *},
            Imaging::IWICImagingFactory,
        },
    },
    core::Interface,
};

use super::flexible_surface::FlexibleSurface;

struct Surfaces {
    width: u32,
    height: u32,
    target: ID2D1Bitmap1,
    staging: ID2D1Bitmap1,
}
pub(super) struct CompositionTarget {
    chain: IDXGISwapChain1,
    buffer: Option<BackBuffer>,
    extent: (u32, u32),
}
pub(super) struct OffscreenD2d {
    pub(super) preference: weasel_core::render_backend::D2dDevicePreference,
    pub(super) drawing_device: Option<crate::render_diagnostics::DrawingDevice>,
    drawing: D2dDrawing,
    device: ID3D11Device,
    surfaces: Option<Surfaces>,
}
struct Mapped<'a>(&'a ID2D1Bitmap1, D2D1_MAPPED_RECT);
impl Drop for Mapped<'_> {
    fn drop(&mut self) {
        // SAFETY: this guard holds the sole successful read mapping.
        let _ = unsafe { self.0.Unmap() };
    }
}
impl OffscreenD2d {
    pub(super) fn new(
        factory: &ID2D1Factory2,
        imaging: &IWICImagingFactory,
        preference: weasel_core::render_backend::D2dDevicePreference,
    ) -> Result<Self, String> {
        let device = create_independent_direct3d_device(preference).map_err(|e| e.to_string())?;
        let dxgi = device.cast::<IDXGIDevice>().map_err(|e| e.to_string())?;
        // SAFETY: all resources are created and live on the initialized renderer STA.
        let (context, brush) = unsafe {
            let d2d = factory.CreateDevice(&dxgi).map_err(|e| e.to_string())?;
            let base: &ID2D1Device = &d2d;
            let context = base
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)
                .map_err(|e| e.to_string())?;
            context.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            let brush = context
                .CreateSolidColorBrush(
                    &D2D1_COLOR_F {
                        r: 0.,
                        g: 0.,
                        b: 0.,
                        a: 1.,
                    },
                    None,
                )
                .map_err(|e| e.to_string())?;
            (context, brush)
        };
        Ok(Self {
            preference,
            drawing_device: crate::graphics::actual_d2d_device(&device),
            drawing: D2dDrawing {
                context,
                brush,
                d2d_factory: factory.clone(),
                imaging_factory: imaging.clone(),
                icon_cache: None,
            },
            device,
            surfaces: None,
        })
    }

    /// Retain the device and font owner while discarding the frame-sized
    /// target and CPU staging bitmap when idle.
    pub(super) fn trim_surfaces(&mut self) {
        // SAFETY: owner thread outside a draw; detach before dropping target.
        unsafe {
            self.drawing.context.SetTarget(None::<&ID2D1Image>);
        }
        self.surfaces = None;
        self.drawing.icon_cache = None;
    }

    fn ensure(&mut self, w: u32, h: u32) -> windows::core::Result<()> {
        if self
            .surfaces
            .as_ref()
            .is_some_and(|s| s.width == w && s.height == h)
        {
            return Ok(());
        }
        // SAFETY: no draw is active; target and staging own independent COM refs.
        unsafe {
            self.drawing.context.SetTarget(None::<&ID2D1Image>);
            self.surfaces = None;
            let size = D2D_SIZE_U {
                width: w,
                height: h,
            };
            let properties = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..Default::default()
            };
            let target = self
                .drawing
                .context
                .CreateBitmap(size, None, 0, &properties)?;
            let staging = self.drawing.context.CreateBitmap(
                size,
                None,
                0,
                &D2D1_BITMAP_PROPERTIES1 {
                    bitmapOptions: D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                    ..properties
                },
            )?;
            self.drawing.context.SetTarget(&target);
            self.surfaces = Some(Surfaces {
                width: w,
                height: h,
                target,
                staging,
            });
        }
        Ok(())
    }

    fn draw_scene(
        &mut self,
        text: &TextGraphics,
        icons: &mut StatusIcons,
        scene: &RenderScene,
        style: &Style,
        scale: f32,
    ) -> Result<(), String> {
        let factory = text.factory_ref().ok_or("missing DirectWrite factory")?;
        let drawing = &mut self.drawing;
        // SAFETY: the offscreen target belongs to this thread, and EndDraw
        // is called even if a drawing command returns an error.
        unsafe {
            drawing
                .context
                .SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE(style.values.antialias_mode));
            drawing.context.BeginDraw();
            drawing.context.Clear(None);
        }
        let result = (|| -> windows::core::Result<()> {
            for command in &scene.commands {
                match command.kind {
                    DrawKind::Shadow | DrawKind::Fill => drawing.fill(
                        command.rect,
                        command.color,
                        command.corners,
                        &FillSettings {
                            radius: command.radius as u32,
                            shadow: command.kind == DrawKind::Shadow,
                            shadow_x: (style.values.shadow_offset_x as f32 * scale) as i32,
                            shadow_y: (style.values.shadow_offset_y as f32 * scale) as i32,
                            blur_radius: style.values.shadow_radius as f32 * scale,
                        },
                    )?,
                    DrawKind::Stroke => drawing.stroke(
                        command.rect,
                        command.color,
                        command.radius,
                        command.corners,
                        command.stroke_width as f32,
                    )?,
                    DrawKind::Text => {
                        let index = match command.text_role {
                            TextRole::Preedit => 0,
                            TextRole::Label => 2,
                            TextRole::Comment => 3,
                            _ => 1,
                        };
                        if let Some(format) = text.active_format(index) {
                            drawing.draw_text_layout(
                                factory,
                                format,
                                &command.text,
                                command.rect,
                                scene.direction,
                                command.color,
                            )?;
                        }
                    }
                    DrawKind::Icon => {
                        let (icon, changed) = icons.resolve(command.icon, style);
                        if changed {
                            drawing.icon_cache = None;
                        }
                        if icon != 0 {
                            drawing.draw_icon(icon, command.rect)?;
                        }
                    }
                    _ => {}
                }
            }
            Ok(())
        })();
        // SAFETY: the paired draw scope is on the same owning thread.
        let end = unsafe { drawing.context.EndDraw(None, None) };
        result.and(end).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// # Safety
    /// A renderer-owned live composition handle must outlive the returned target.
    pub(super) unsafe fn open_composition(
        &self,
        handle: *mut std::ffi::c_void,
        width: u32,
        height: u32,
    ) -> Result<CompositionTarget, String> {
        let description = DXGI_SWAP_CHAIN_DESC1 {
            Width: width,
            Height: height,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            BufferCount: 2,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            ..Default::default()
        };
        // SAFETY: authenticated live handle, D3D11 device owned by this STA.
        let chain = unsafe {
            let factory = CreateDXGIFactory2::<IDXGIFactory2>(DXGI_CREATE_FACTORY_FLAGS(0))
                .and_then(|f| f.cast::<IDXGIFactoryMedia>())
                .map_err(|e| e.to_string())?;
            factory.CreateSwapChainForCompositionSurfaceHandle(
                &self.device,
                Some(HANDLE(handle)),
                &description,
                None::<&IDXGIOutput>,
            )
        }
        .map_err(|e| e.to_string())?;
        let buffer =
            BackBuffer::attach(&self.drawing.context, &chain).map_err(|e| e.to_string())?;
        Ok(CompositionTarget {
            chain,
            buffer: Some(buffer),
            extent: (width, height),
        })
    }

    pub(super) fn present_composition(
        &mut self,
        target: &mut CompositionTarget,
        text: &TextGraphics,
        icons: &mut StatusIcons,
        frame: &super::PreparedFrame,
    ) -> Result<(), String> {
        let super::PreparedScene::Direct2d(scene) = &frame.scene else {
            return Err("composition requires Direct2D scene".into());
        };
        let extent = (frame.metadata.width, frame.metadata.height);
        let (width, height) = extent;
        if target.extent != extent {
            // SAFETY: this target is exclusively leased to the producer.
            // Detach its bitmap and release before resizing.
            unsafe {
                self.drawing.context.SetTarget(None::<&ID2D1Image>);
            }
            target.buffer = None;
            // SAFETY: prior target is detached and all backbuffer references were released.
            unsafe {
                target
                    .chain
                    .ResizeBuffers(
                        2,
                        width,
                        height,
                        DXGI_FORMAT_B8G8R8A8_UNORM,
                        DXGI_SWAP_CHAIN_FLAG(0),
                    )
                    .map_err(|e| e.to_string())?;
            }
            target.buffer = Some(
                BackBuffer::attach(&self.drawing.context, &target.chain)
                    .map_err(|e| e.to_string())?,
            );
            target.extent = extent;
        }
        let buffer = target
            .buffer
            .as_ref()
            .ok_or("missing composition backbuffer")?;
        // SAFETY: the target is a live bitmap on the same D2D device and STA.
        unsafe {
            self.drawing.context.SetTarget(&buffer.bitmap);
        }
        self.draw_scene(text, icons, scene, frame.frame.style(), frame.scale)?;
        // SAFETY: EndDraw successfully completed, DXGI owns swap chain buffer synchronization.
        unsafe { target.chain.Present(0, DXGI_PRESENT(0)).ok() }.map_err(|e| e.to_string())
    }

    pub(super) fn open_flexible(
        &self,
        handle: &std::os::windows::io::OwnedHandle,
        capacity: (u32, u32),
    ) -> Result<FlexibleSurface, String> {
        FlexibleSurface::new(&self.device, &self.drawing.context, handle, capacity)
    }
    pub(super) fn present_flexible(
        &mut self,
        target: &mut FlexibleSurface,
        text: &TextGraphics,
        icons: &mut StatusIcons,
        frame: &super::PreparedFrame,
    ) -> Result<(), String> {
        let super::PreparedScene::Direct2d(scene) = &frame.scene else {
            return Err("invalid Direct2D scene".into());
        };
        let bitmap = target.begin()?;
        // SAFETY: this bitmap belongs to our live device context; OS buffer availability is checked.
        unsafe {
            self.drawing.context.SetTarget(bitmap);
        }
        let result = self.draw_scene(text, icons, scene, frame.frame.style(), frame.scale);
        // SAFETY: draw_scene balances EndDraw on all Result paths.
        unsafe {
            self.drawing.context.SetTarget(None::<&ID2D1Image>);
        }
        result?;
        target.present(frame.metadata.width, frame.metadata.height)
    }
    pub(super) fn render(
        &mut self,
        text: &TextGraphics,
        icons: &mut StatusIcons,
        scene: &RenderScene,
        style: &Style,
        scale: f32,
        extent: (u32, u32),
    ) -> Result<Vec<u8>, String> {
        let (w, h) = extent;
        self.ensure(w, h).map_err(|e| e.to_string())?;
        self.draw_scene(text, icons, scene, style, scale)?;
        let surfaces = self.surfaces.as_ref().ok_or("missing offscreen surfaces")?;
        // SAFETY: drawing is complete, and the staging bitmap is CPU_READ.
        let mapped = unsafe {
            surfaces
                .staging
                .CopyFromBitmap(None, &surfaces.target, None)
                .map_err(|e| e.to_string())?;
            Mapped(
                &surfaces.staging,
                surfaces
                    .staging
                    .Map(D2D1_MAP_OPTIONS_READ)
                    .map_err(|e| e.to_string())?,
            )
        };
        let stride = w as usize * 4;
        let pitch = mapped.1.pitch as usize;
        if mapped.1.bits.is_null() || pitch < stride {
            return Err("invalid Direct2D staging pitch".into());
        }
        let mut pixels = Vec::with_capacity(stride * h as usize);
        for row in 0..h as usize {
            // SAFETY: Map guarantees h rows of pitch bytes; only the
            // requested pixel bytes are copied before Unmap.
            let line =
                unsafe { std::slice::from_raw_parts(mapped.1.bits.add(row * pitch), stride) };
            pixels.extend_from_slice(line);
        }
        Ok(pixels)
    }
}
impl Drop for OffscreenD2d {
    fn drop(&mut self) {
        // SAFETY: renderer-thread resources are released outside the draw scope.
        unsafe {
            self.drawing.context.SetTarget(None::<&ID2D1Image>);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::{
        Graphics::Imaging::CLSID_WICImagingFactory,
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
    };
    #[test]
    fn device_preference_selects_real_adapter_in_requested_order() {
        use weasel_core::render_backend::D2dDevicePreference::{CpuFirst, GpuFirst};
        use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
        let adapter = |device: ID3D11Device| {
            let dxgi = device.cast::<IDXGIDevice>().unwrap();
            // SAFETY: live device and owned adapter.
            let desc = unsafe { dxgi.GetAdapter().unwrap().GetDesc().unwrap() };
            String::from_utf16_lossy(&desc.Description)
        };
        let warp = crate::graphics::create_direct3d_device_for(D3D_DRIVER_TYPE_WARP).unwrap();
        use crate::render_diagnostics::DrawingDevice;
        assert_eq!(
            crate::graphics::actual_d2d_device(&warp),
            Some(DrawingDevice::Warp)
        );
        assert_eq!(
            adapter(create_independent_direct3d_device(CpuFirst).unwrap()),
            adapter(warp)
        );
        if let Ok(hardware) = crate::graphics::create_direct3d_device_for(D3D_DRIVER_TYPE_HARDWARE)
        {
            assert_eq!(
                crate::graphics::actual_d2d_device(&hardware),
                Some(DrawingDevice::Hardware)
            );
            assert_eq!(
                adapter(create_independent_direct3d_device(GpuFirst).unwrap()),
                adapter(hardware)
            );
        }
    }
    #[test]
    fn idle_trim_keeps_device_context_and_recreates_only_surfaces() {
        let _sta = crate::process::Sta::new().unwrap();
        // SAFETY: test owns the STA and all created COM interfaces.
        let (factory, imaging) = unsafe {
            (
                D2D1CreateFactory::<ID2D1Factory2>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
                    .unwrap(),
                CoCreateInstance::<_, IWICImagingFactory>(
                    &CLSID_WICImagingFactory,
                    None,
                    CLSCTX_INPROC_SERVER,
                )
                .unwrap(),
            )
        };
        let mut renderer = OffscreenD2d::new(&factory, &imaging, Default::default()).unwrap();
        renderer.ensure(128, 64).unwrap();
        let context = renderer.drawing.context.clone();
        renderer.trim_surfaces();
        assert!(renderer.surfaces.is_none());
        assert_eq!(renderer.drawing.context, context);
        renderer.ensure(256, 128).unwrap();
        assert_eq!(renderer.drawing.context, context);
        assert_eq!(renderer.surfaces.as_ref().unwrap().width, 256);
    }
}
