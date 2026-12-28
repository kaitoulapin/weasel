#![forbid(unsafe_code)]
//! Experimental GPU Vello renderer. The candidate scene, path and shaped
//! glyph positions stay independent of Windows. Readback is retained for
//! offscreen comparison and platforms without a transparent GPU surface.
use std::{sync::mpsc, time::Duration};
pub use vello::wgpu;
use vello::{AaConfig, AaSupport, RenderParams, Renderer, RendererOptions, Scene};
mod presentation;
mod resources;
#[cfg(feature = "vello_gpu")]
mod sparse;
pub use presentation::GpuPresenter;
pub use vello::{
    Glyph,
    kurbo::{Affine, BezPath, Point},
    peniko::{Blob, Fill, FontData},
};
use vello::{
    kurbo::{Rect as KRect, Stroke},
    peniko::{Color, ImageAlphaType, ImageBrush, ImageData, ImageFormat},
};
use weasel_core::{
    candidate::layout::Rect,
    candidate::path::rounded_path,
    candidate::scene::{DrawCommand, DrawKind},
    render_backend::VelloGpuBackend,
};

#[derive(Clone, Copy)]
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
    /// OpenType design-space coordinates normalized in fvar axis order.
    pub normalized_coords: Vec<vello::NormalizedCoord>,
    pub glyphs: Vec<Glyph>,
    pub color: u32,
}
/// A text decoration in baseline-local coordinates. DirectWrite supplies
/// all dimensions and the transform, so there is no font-metric estimation.
pub struct TextDecoration {
    pub width: f32,
    pub offset: f32,
    pub thickness: f32,
    pub transform: Affine,
    pub color: u32,
}

/// Native vector outlines for faces with algorithmic style simulation.
pub struct TextOutline {
    pub path: BezPath,
    pub fill: Fill,
    pub transform: Affine,
    pub color: u32,
}

pub enum TextPrimitive {
    Glyphs(GlyphRun),
    Outline(TextOutline),
    Decoration(TextDecoration),
}

/// Normalize tagged design-space values using the same font reader as Vello.
/// It handles fvar ordering, clamping and avar mapping; unknown tags are
/// ignored. No platform-specific font selection occurs in this crate.
pub fn normalize_font_axes(
    font: &FontData,
    axes: &[([u8; 4], f32)],
) -> Result<Vec<vello::NormalizedCoord>, String> {
    use skrifa::{FontRef, MetadataProvider, Tag};
    let face = FontRef::from_index(font.data.as_ref(), font.index).map_err(|e| e.to_string())?;
    let location = face
        .axes()
        .location(axes.iter().map(|(tag, value)| (Tag::new(tag), *value)));
    Ok(location
        .coords()
        .iter()
        .map(|coordinate| coordinate.to_bits())
        .collect())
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
/// The experimental sparse renderer is opt-in at build time; Classic remains
/// available in the same binary for controlled comparisons.
pub fn algorithm_name() -> &'static str {
    if sparse_requested() {
        "Vello GPU (sparse strips)"
    } else {
        "Vello Classic"
    }
}
fn sparse_requested() -> bool {
    cfg!(feature = "vello_gpu")
        && std::env::var_os("WEASEL_VELLO_ALGORITHM").as_deref()
            != Some(std::ffi::OsStr::new("classic"))
}
pub struct VelloScene {
    classic: Scene,
    #[cfg(feature = "vello_gpu")]
    sparse: Option<sparse::Commands>,
}
impl Default for VelloScene {
    fn default() -> Self {
        Self {
            classic: Scene::new(),
            #[cfg(feature = "vello_gpu")]
            sparse: sparse_requested().then(Vec::new),
        }
    }
}

impl VelloScene {
    pub fn geometry(&mut self, command: &DrawCommand, shadow: &Shadow) {
        if command.color >> 24 == 0 {
            return;
        }
        let r = command.rect;
        if r.left >= r.right || r.top >= r.bottom {
            return;
        }
        #[cfg(feature = "vello_gpu")]
        if let Some(commands) = &mut self.sparse {
            commands.push(sparse::Command::Geometry(command.clone(), *shadow));
            return;
        }
        let c = color(command.color);
        match command.kind {
            DrawKind::Fill => {
                self.classic
                    .fill(Fill::NonZero, Affine::IDENTITY, c, None, &path(command))
            }
            DrawKind::Stroke => {
                if command.stroke_width > 0 {
                    self.classic.stroke(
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
                    self.classic.draw_blurred_rounded_rect(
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
    pub fn text(&mut self, primitive: TextPrimitive) {
        #[cfg(feature = "vello_gpu")]
        if let Some(commands) = &mut self.sparse {
            commands.push(sparse::Command::Text(primitive));
            return;
        }
        match primitive {
            TextPrimitive::Glyphs(run) => self.glyphs(run),
            TextPrimitive::Outline(outline) => {
                if outline.color >> 24 != 0 && !outline.path.is_empty() {
                    self.classic.fill(
                        outline.fill,
                        outline.transform,
                        color(outline.color),
                        None,
                        &outline.path,
                    );
                }
            }
            TextPrimitive::Decoration(decoration) => {
                if decoration.color >> 24 == 0
                    || decoration.width <= 0.0
                    || decoration.thickness <= 0.0
                {
                    return;
                }
                let offset = f64::from(decoration.offset);
                self.classic.fill(
                    Fill::NonZero,
                    decoration.transform,
                    color(decoration.color),
                    None,
                    &KRect::new(
                        0.0,
                        offset,
                        f64::from(decoration.width),
                        offset + f64::from(decoration.thickness),
                    ),
                );
            }
        }
    }

    fn glyphs(&mut self, run: GlyphRun) {
        if run.color >> 24 == 0 || run.glyphs.is_empty() {
            return;
        }
        self.classic
            .draw_glyphs(&run.font)
            .font_size(run.size)
            .transform(run.transform)
            .glyph_transform(run.glyph_transform)
            .normalized_coords(&run.normalized_coords)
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
        #[cfg(feature = "vello_gpu")]
        if let Some(commands) = &mut self.sparse {
            commands.push(sparse::Command::Image {
                rect,
                width,
                height,
                pixels,
            });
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
        self.classic.draw_image(image.as_ref(), transform);
    }
}

/// GPU backend for the opt-in experiment. Rendering is independent of the
/// presentation target; only the compatibility path requires CPU readback.
pub struct VelloGpu {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Engine,
    frames: resources::FrameResources,
}
enum Engine {
    Classic(Box<Renderer>),
    #[cfg(feature = "vello_gpu")]
    Sparse(Box<sparse::Gpu>),
}
fn gpu_backends(backend: VelloGpuBackend) -> wgpu::Backends {
    match backend {
        VelloGpuBackend::Auto => {
            let supported = wgpu::Backends::DX12 | wgpu::Backends::VULKAN;
            wgpu::Backends::from_env().unwrap_or(supported) & supported
        }
        VelloGpuBackend::Dx12 => wgpu::Backends::DX12,
        VelloGpuBackend::Vulkan => wgpu::Backends::VULKAN,
    }
}

impl VelloGpu {
    pub fn new(backend: VelloGpuBackend) -> Result<Self, String> {
        let backends = gpu_backends(backend);
        if backends.is_empty() {
            return Err("No supported Vello GPU API selected".into());
        }
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            display: None,
            backends,
            flags: wgpu::InstanceFlags::from_build_config().with_env(),
            memory_budget_thresholds: wgpu::MemoryBudgetThresholds::default(),
            backend_options: wgpu::BackendOptions::from_env_or_default(),
        });
        // Unlike wgpu's example helper, return an error rather than panicking
        // when a debug adapter name does not match an available device.
        let adapter = if let Ok(name) = std::env::var("WGPU_ADAPTER_NAME") {
            let name = name.to_lowercase();
            pollster::block_on(instance.enumerate_adapters(backends))
                .into_iter()
                .find(|adapter| adapter.get_info().name.to_lowercase().contains(&name))
                .ok_or("No matching Vello GPU adapter")?
        } else {
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::from_env().unwrap_or_default(),
                ..Default::default()
            }))
            .map_err(|error| error.to_string())?
        };
        let optional_features = wgpu::Features::CLEAR_TEXTURE | wgpu::Features::PIPELINE_CACHE;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("Rabbit Vello"),
            required_features: adapter.features() & optional_features,
            required_limits: resources::device_limits(
                sparse_requested(),
                adapter.get_info().backend,
            ),
            // Candidate windows are small, not throughput-oriented GPU scenes.
            memory_hints: resources::memory_hint(sparse_requested(), adapter.get_info().backend),
            ..Default::default()
        }))
        .map_err(|error| error.to_string())?;
        let info = device.adapter_info();
        eprintln!("Vello GPU: {:?} ({})", info.backend, info.name);
        let classic = || {
            Renderer::new(
                &device,
                RendererOptions {
                    antialiasing_support: AaSupport::area_only(),
                    num_init_threads: resources::init_threads()
                        .or(RendererOptions::default().num_init_threads),
                    ..Default::default()
                },
            )
            .map(|r| Engine::Classic(Box::new(r)))
            .map_err(|e| e.to_string())
        };
        #[cfg(feature = "vello_gpu")]
        let renderer = if sparse_requested() {
            Engine::Sparse(Box::new(sparse::Gpu::new(
                &device,
                &queue,
                resources::reuse_enabled(),
            )?))
        } else {
            classic()?
        };
        #[cfg(not(feature = "vello_gpu"))]
        let renderer = classic()?;
        Ok(Self {
            instance,
            adapter,
            device,
            queue,
            renderer,
            frames: resources::FrameResources::new(resources::reuse_enabled()),
        })
    }
    /// Submit a tiny real scene before the first interactive frame so driver
    /// and shader initialization do not take place on the first key press.
    pub fn warm_up(&mut self) -> Result<(), String> {
        let mut scene = VelloScene::default();
        scene.geometry(
            &DrawCommand {
                kind: DrawKind::Fill,
                rect: Rect {
                    left: 0,
                    top: 0,
                    right: 8,
                    bottom: 8,
                },
                color: 0xffffffff,
                ..Default::default()
            },
            &Shadow {
                offset_x: 0,
                offset_y: 0,
                blur: 0.0,
            },
        );
        if self.frames.enabled() {
            let device = self.device.clone();
            presentation::checked(&device, || {
                let _texture = self.render_texture(&scene, 8, 8)?;
                self.wait_for_idle(Duration::from_secs(10))
            })
        } else {
            self.render(&scene, 8, 8).map(|_| ())
        }
    }
    pub fn instance(&self) -> &wgpu::Instance {
        &self.instance
    }
    pub fn wait_for_idle(&self, timeout: Duration) -> Result<(), String> {
        self.device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(timeout),
            })
            .map_err(|e| e.to_string())
            .map(|_| ())
    }
    pub fn source_is_premultiplied(&self) -> bool {
        match &self.renderer {
            Engine::Classic(_) => false,
            #[cfg(feature = "vello_gpu")]
            Engine::Sparse(_) => true,
        }
    }
    pub fn backend(&self) -> wgpu::Backend {
        self.adapter.get_info().backend
    }
    pub fn device_type(&self) -> wgpu::DeviceType {
        self.device.adapter_info().device_type
    }
    fn render_texture(
        &mut self,
        scene: &VelloScene,
        width: u32,
        height: u32,
    ) -> Result<wgpu::Texture, String> {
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
        let usage = (if self.source_is_premultiplied() {
            wgpu::TextureUsages::RENDER_ATTACHMENT
        } else {
            wgpu::TextureUsages::STORAGE_BINDING
        }) | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::TEXTURE_BINDING;
        // Queue ordering makes it safe to reuse the same exact-size source:
        // the previous GPU conversion/presentation pass is already submitted.
        let texture = self.frames.texture(&self.device, size, usage);
        match &mut self.renderer {
            Engine::Classic(renderer) => renderer
                .render_to_texture(
                    &self.device,
                    &self.queue,
                    &scene.classic,
                    &texture.create_view(&Default::default()),
                    &RenderParams {
                        base_color: Color::from_rgba8(0, 0, 0, 0),
                        width,
                        height,
                        antialiasing_method: AaConfig::Area,
                    },
                )
                .map_err(|e| e.to_string())?,
            #[cfg(feature = "vello_gpu")]
            Engine::Sparse(renderer) => renderer.render(
                &self.device,
                &self.queue,
                scene.sparse.as_ref().ok_or("sparse scene mismatch")?,
                &texture,
            )?,
        }
        Ok(texture)
    }
    pub fn render(
        &mut self,
        scene: &VelloScene,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, String> {
        // A failed direct presentation may signal a lost device; the
        // compatibility path must report GPU errors instead of panicking.
        let device = self.device.clone();
        presentation::checked(&device, || {
            let texture = self.render_texture(scene, width, height)?;
            self.read_pixels(&texture, true)
        })
    }
    /// Public wgpu allocator report for the isolated experiment.
    #[cfg(feature = "vello_gpu")]
    pub fn allocator_report(&self) -> Option<wgpu::AllocatorReport> {
        self.device.generate_allocator_report()
    }
    /// Benchmark the same render workload and wait for actual GPU completion
    /// without copying pixels to host memory. Only used by the experimental
    /// comparison harness.
    #[cfg(feature = "vello_gpu")]
    pub fn render_completed(
        &mut self,
        scene: &VelloScene,
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        let device = self.device.clone();
        presentation::checked(&device, || {
            let _texture = self.render_texture(scene, width, height)?;
            self.wait_for_idle(Duration::from_secs(10))
        })
    }
    fn read_pixels(
        &mut self,
        texture: &wgpu::Texture,
        straight_rgba: bool,
    ) -> Result<Vec<u8>, String> {
        let size = texture.size();
        let (width, height) = (size.width, size.height);
        let row = width.checked_mul(4).ok_or("Row overflow")?;
        let padded =
            row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let bytes = u64::from(padded) * u64::from(height);
        let buffer = self.frames.take_readback(&self.device, bytes);
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Rabbit Vello readback encoder"),
            });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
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
            .slice(..bytes)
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
            .slice(..bytes)
            .get_mapped_range()
            .map_err(|e| e.to_string())?;
        let mut pixels = Vec::with_capacity(row as usize * height as usize);
        // Classic writes straight RGBA, Sparse Strips writes premultiplied RGBA.
        // DirectComposition expects premultiplied BGRA.
        for chunk in mapped.chunks_exact(padded as usize).take(height as usize) {
            if !straight_rgba {
                pixels.extend_from_slice(&chunk[..row as usize]);
                continue;
            }
            for rgba in chunk[..row as usize].as_chunks::<4>().0 {
                let a = u16::from(rgba[3]);
                let mul = |v: u8| {
                    if self.source_is_premultiplied() {
                        v
                    } else {
                        ((u16::from(v) * a + 127) / 255) as u8
                    }
                };
                pixels.extend([mul(rgba[2]), mul(rgba[1]), mul(rgba[0]), rgba[3]]);
            }
        }
        drop(mapped);
        buffer.unmap();
        self.frames.recycle_readback(buffer);
        Ok(pixels)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use weasel_core::candidate::path::Corners;
    #[test]
    fn explicit_gpu_backend_masks_select_only_the_requested_api() {
        assert_eq!(gpu_backends(VelloGpuBackend::Dx12), wgpu::Backends::DX12);
        assert_eq!(
            gpu_backends(VelloGpuBackend::Vulkan),
            wgpu::Backends::VULKAN
        );
    }
    #[cfg(target_os = "windows")]
    #[test]
    fn gpu_renders_distinct_variable_font_instances() {
        use skrifa::{FontRef, MetadataProvider};
        let path = std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap())
            .join("Fonts")
            .join("bahnschrift.ttf");
        let font = FontData::new(Blob::from(std::fs::read(path).unwrap()), 0);
        let face = FontRef::from_index(font.data.as_ref(), font.index).unwrap();
        let id = face.charmap().map('A').unwrap().to_u32();
        let mut gpu = VelloGpu::new(VelloGpuBackend::Auto).unwrap();
        let mut ink = Vec::new();
        let mut frames = Vec::new();
        for weight in [300.0, 700.0] {
            let coords =
                normalize_font_axes(&font, &[(*b"wght", weight), (*b"wdth", 100.0)]).unwrap();
            let mut scene = VelloScene::default();
            scene.text(TextPrimitive::Glyphs(GlyphRun {
                font: font.clone(),
                size: 48.0,
                transform: Affine::IDENTITY,
                glyph_transform: None,
                normalized_coords: coords,
                glyphs: vec![Glyph {
                    id,
                    x: 8.0,
                    y: 58.0,
                }],
                color: 0xffffffff,
            }));
            let pixels = gpu.render(&scene, 80, 80).unwrap();
            ink.push(
                pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|pixel| u64::from(pixel[3]))
                    .sum::<u64>(),
            );
            frames.push(pixels);
        }
        assert_ne!(frames[0], frames[1]);
        assert!(ink[0] > 0);
        assert!(
            ink[1] > ink[0],
            "heavier font instance should have more ink"
        );
    }

    #[test]
    fn gpu_renders_horizontal_and_rotated_text_decorations() {
        let mut gpu = VelloGpu::new(VelloGpuBackend::Auto).expect("GPU-adapter creation");
        let mut scene = VelloScene::default();
        scene.text(TextPrimitive::Decoration(TextDecoration {
            width: 8.0,
            offset: 3.0,
            thickness: 2.0,
            transform: Affine::translate((2.0, 2.0)),
            color: 0xff0000ff,
        }));
        scene.text(TextPrimitive::Decoration(TextDecoration {
            width: 8.0,
            offset: 0.0,
            thickness: 2.0,
            transform: Affine::translate((20.0, 2.0))
                * Affine::new([0.0, 1.0, -1.0, 0.0, 0.0, 0.0]),
            color: 0xffff0000,
        }));
        let bytes = gpu.render(&scene, 24, 24).unwrap();
        let pixel = |x: usize, y: usize| &bytes[(y * 24 + x) * 4..(y * 24 + x) * 4 + 4];
        assert_eq!(pixel(5, 5), &[0, 0, 255, 255]);
        assert_eq!(pixel(19, 5), &[255, 0, 0, 255]);
        assert_eq!(pixel(13, 5), &[0, 0, 0, 0]);
    }

    #[test]
    fn gpu_preserves_premultiplied_images_and_rounded_shadows() {
        let mut gpu = VelloGpu::new(VelloGpuBackend::Auto).unwrap();
        let mut scene = VelloScene::default();
        scene.geometry(
            &DrawCommand {
                kind: DrawKind::Shadow,
                rect: Rect {
                    left: 4,
                    top: 4,
                    right: 20,
                    bottom: 20,
                },
                color: 0x80000000,
                radius: 4.0,
                ..Default::default()
            },
            &Shadow {
                offset_x: 0,
                offset_y: 0,
                blur: 2.0,
            },
        );
        scene.bgra_image(
            Rect {
                left: 8,
                top: 8,
                right: 16,
                bottom: 16,
            },
            2,
            2,
            [0, 0, 128, 128].repeat(4),
        );
        let bytes = gpu.render(&scene, 24, 24).unwrap();
        let pixel = |x: usize, y: usize| &bytes[(y * 24 + x) * 4..(y * 24 + x) * 4 + 4];
        assert!(
            pixel(12, 12)[2] >= 125,
            "icon color lost or multiplied twice: {:?}",
            pixel(12, 12)
        );
        assert!(pixel(12, 12)[3] >= 128);
        assert!(pixel(3, 12)[3] > 0, "shadow not rendered");
        assert_eq!(pixel(0, 0), &[0, 0, 0, 0]);
    }

    #[test]
    fn gpu_render_produces_real_premultiplied_pixels() {
        let mut gpu = VelloGpu::new(VelloGpuBackend::Auto).expect("GPU-adapter creation");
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
