#![forbid(unsafe_code)]
//! Experimental GPU Vello renderer. The candidate scene, path and shaped
//! glyph positions stay independent of Windows. GPU readback is intentional
//! for the first visual comparison; presentation interop is a later step.
use std::{sync::mpsc, time::Duration};
use vello::{AaConfig, AaSupport, RenderParams, Renderer, RendererOptions, Scene, wgpu};
pub use vello::{
    Glyph,
    kurbo::Affine,
    peniko::{Blob, FontData},
};
use vello::{
    kurbo::{BezPath, Rect as KRect, Stroke},
    peniko::{Color, Fill, ImageAlphaType, ImageBrush, ImageData, ImageFormat},
};
use weasel_core::{
    candidate::layout::Rect,
    candidate::path::rounded_path,
    candidate::scene::{DrawCommand, DrawKind},
};

pub struct Shadow {
    pub offset_x: i32,
    pub offset_y: i32,
    pub blur: f32,
}
pub struct GlyphRun {
    pub font: FontData,
    pub size: f32,
    pub transform: Affine,
    pub glyph_transform: Option<Affine>,
    pub glyphs: Vec<Glyph>,
    pub color: u32,
}
fn color(v: u32) -> Color {
    Color::from_rgba8(v as u8, (v >> 8) as u8, (v >> 16) as u8, (v >> 24) as u8)
}
fn path(command: &DrawCommand) -> BezPath {
    let legacy = rounded_path(command.rect, command.radius, command.corners);
    let mut path = BezPath::new();
    path.move_to((legacy.start.x as f64, legacy.start.y as f64));
    for segment in legacy.segments {
        let end = (segment.end.x as f64, segment.end.y as f64);
        if segment.cubic {
            path.curve_to(
                (segment.control_a.x as f64, segment.control_a.y as f64),
                (segment.control_b.x as f64, segment.control_b.y as f64),
                end,
            );
        } else {
            path.line_to(end);
        }
    }
    path.close_path();
    path
}
#[derive(Default)]
pub struct VelloScene(Scene);
impl VelloScene {
    pub fn geometry(&mut self, command: &DrawCommand, shadow: &Shadow) {
        if command.color >> 24 == 0 {
            return;
        }
        let r = command.rect;
        if r.left >= r.right || r.top >= r.bottom {
            return;
        }
        let c = color(command.color);
        match command.kind {
            DrawKind::Fill => self
                .0
                .fill(Fill::NonZero, Affine::IDENTITY, c, None, &path(command)),
            DrawKind::Stroke => {
                if command.stroke_width > 0 {
                    self.0.stroke(
                        &Stroke::new(command.stroke_width as f64),
                        Affine::IDENTITY,
                        c,
                        None,
                        &path(command),
                    );
                }
            }
            DrawKind::Shadow => {
                // Vello's analytic Gaussian shadow uses a uniform rounded
                // rectangle. Selective-corner shadow parity is not promised.
                let rect = KRect::new(
                    (r.left + shadow.offset_x) as f64,
                    (r.top + shadow.offset_y) as f64,
                    (r.right + shadow.offset_x) as f64,
                    (r.bottom + shadow.offset_y) as f64,
                );
                let radius = (command.radius as f64)
                    .max(0.0)
                    .min(rect.width().min(rect.height()) / 2.0);
                if shadow.blur > 0.0 {
                    self.0.draw_blurred_rounded_rect(
                        Affine::IDENTITY,
                        rect,
                        c,
                        radius,
                        shadow.blur as f64,
                    );
                }
            }
            _ => {}
        }
    }
    pub fn glyphs(&mut self, run: GlyphRun) {
        if run.color >> 24 == 0 || run.glyphs.is_empty() {
            return;
        }
        self.0
            .draw_glyphs(&run.font)
            .font_size(run.size)
            .transform(run.transform)
            .glyph_transform(run.glyph_transform)
            .brush(color(run.color))
            .draw(Fill::NonZero, run.glyphs.into_iter());
    }
    pub fn bgra_image(&mut self, rect: Rect, width: u32, height: u32, pixels: Vec<u8>) {
        if width == 0
            || height == 0
            || ImageFormat::Bgra8.size_in_bytes(width, height) != Some(pixels.len())
        {
            return;
        }
        let image = ImageBrush::new(ImageData {
            data: Blob::from(pixels),
            format: ImageFormat::Bgra8,
            alpha_type: ImageAlphaType::AlphaPremultiplied,
            width,
            height,
        });
        let transform = Affine::translate((rect.left as f64, rect.top as f64))
            * Affine::scale_non_uniform(
                (rect.right - rect.left) as f64 / width as f64,
                (rect.bottom - rect.top) as f64 / height as f64,
            );
        self.0.draw_image(image.as_ref(), transform);
    }
}

/// GPU backend for the opt-in experiment. The old HWND/DComp host is kept;
/// readback produces premultiplied BGRA for a single presentation bitmap.
pub struct VelloGpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
}
impl VelloGpu {
    pub fn new() -> Result<Self, String> {
        let mut context = vello::util::RenderContext::new();
        let id =
            pollster::block_on(context.device(None)).ok_or("No compatible Vello GPU device")?;
        let handle = &context.devices[id];
        let device = handle.device.clone();
        let queue = handle.queue.clone();
        let renderer = Renderer::new(
            &device,
            RendererOptions {
                antialiasing_support: AaSupport::area_only(),
                ..Default::default()
            },
        )
        .map_err(|e| e.to_string())?;
        Ok(Self {
            device,
            queue,
            renderer,
        })
    }
    pub fn render(
        &mut self,
        scene: &VelloScene,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, String> {
        if width == 0
            || height == 0
            || width > self.device.limits().max_texture_dimension_2d
            || height > self.device.limits().max_texture_dimension_2d
        {
            return Err("Invalid Vello surface dimensions".into());
        }
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Rabbit Vello intermediate"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        self.renderer
            .render_to_texture(
                &self.device,
                &self.queue,
                &scene.0,
                &texture.create_view(&Default::default()),
                &RenderParams {
                    base_color: Color::from_rgba8(0, 0, 0, 0),
                    width,
                    height,
                    antialiasing_method: AaConfig::Area,
                },
            )
            .map_err(|e| e.to_string())?;
        let row = width.checked_mul(4).ok_or("Row overflow")?;
        let padded =
            row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Rabbit Vello readback"),
            size: padded as u64 * height as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Rabbit Vello readback encoder"),
            });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: Some(height),
                },
            },
            size,
        );
        let submission = self.queue.submit([encoder.finish()]);
        let (send, recv) = mpsc::sync_channel(1);
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = send.send(result);
            });
        self.device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(Duration::from_secs(10)),
            })
            .map_err(|e| e.to_string())?;
        recv.recv_timeout(Duration::from_secs(1))
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        let mapped = buffer
            .slice(..)
            .get_mapped_range()
            .map_err(|e| e.to_string())?;
        let mut pixels = Vec::with_capacity(row as usize * height as usize);
        // Vello writes straight RGBA; DirectComposition expects BGRA premul.
        for chunk in mapped.chunks_exact(padded as usize).take(height as usize) {
            for rgba in chunk[..row as usize].as_chunks::<4>().0 {
                let a = u16::from(rgba[3]);
                let mul = |v: u8| ((u16::from(v) * a + 127) / 255) as u8;
                pixels.extend([mul(rgba[2]), mul(rgba[1]), mul(rgba[0]), rgba[3]]);
            }
        }
        drop(mapped);
        buffer.unmap();
        Ok(pixels)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use weasel_core::candidate::path::Corners;
    #[test]
    fn gpu_render_produces_real_premultiplied_pixels() {
        let mut gpu = VelloGpu::new().expect("GPU-adapter creation");
        let mut scene = VelloScene::default();
        scene.geometry(
            &DrawCommand {
                kind: DrawKind::Fill,
                rect: Rect {
                    left: 4,
                    top: 4,
                    right: 20,
                    bottom: 20,
                },
                color: 0x800000ff,
                radius: 0.0,
                corners: Corners::default(),
                ..Default::default()
            },
            &Shadow {
                offset_x: 0,
                offset_y: 0,
                blur: 0.0,
            },
        );
        let bytes = gpu.render(&scene, 24, 24).unwrap();
        assert_eq!(&bytes[..4], &[0, 0, 0, 0]);
        assert_eq!(
            &bytes[(12 * 24 + 12) * 4..(12 * 24 + 12) * 4 + 4],
            &[0, 0, 128, 128]
        );
    }
}
