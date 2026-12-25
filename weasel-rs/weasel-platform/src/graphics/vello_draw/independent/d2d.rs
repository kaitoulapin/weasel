//! HWND-free Direct2D executor, using the same Direct3D device policy and
//! drawing primitives as the legacy candidate window. Both independent
//! backends publish an owned premultiplied BGRA image through the same IPC.
use crate::graphics::{
    D2dDrawing, TextGraphics, bridge::FillSettings, create_direct3d_device, icon::StatusIcons,
};
use weasel_core::{
    Style,
    candidate::scene::{DrawKind, RenderScene, TextRole},
};
use windows::{
    Win32::Graphics::{
        Direct2D::{Common::*, *},
        Dxgi::{Common::*, IDXGIDevice},
        Imaging::IWICImagingFactory,
    },
    core::Interface,
};

struct Surfaces {
    width: u32,
    height: u32,
    target: ID2D1Bitmap1,
    staging: ID2D1Bitmap1,
}
pub(super) struct OffscreenD2d {
    drawing: D2dDrawing,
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
    ) -> Result<Self, String> {
        let device = create_direct3d_device().map_err(|e| e.to_string())?;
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
            drawing: D2dDrawing {
                context,
                brush,
                d2d_factory: factory.clone(),
                imaging_factory: imaging.clone(),
                icon_cache: None,
            },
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
        let mut renderer = OffscreenD2d::new(&factory, &imaging).unwrap();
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
