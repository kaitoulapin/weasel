//! Sparse-strips GPU renderer (Vello GPU, formerly Vello Hybrid).
//! The same native-shaped glyphs, candidate geometry and icons feed both
//! pipelines; the backend owns its resources and uses public wgpu APIs.
use super::{Affine, Fill, KRect, Stroke};
use super::{Shadow, TextPrimitive, color, path, wgpu};
use vello_gpu as gpu;
use weasel_core::candidate::{
    layout::Rect,
    scene::{DrawCommand, DrawKind},
};
pub(super) enum Command {
    Geometry(DrawCommand, Shadow),
    Text(TextPrimitive),
    Image {
        rect: Rect,
        width: u32,
        height: u32,
        pixels: Vec<u8>,
    },
}
pub(super) type Commands = Vec<Command>;
pub(super) struct Gpu {
    renderer: gpu::Renderer,
    resources: gpu::Resources,
    poisoned: bool,
    reuse_scene: bool,
    scene: Option<((u16, u16), gpu::Scene)>,
}
impl Gpu {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        reuse_scene: bool,
    ) -> Result<Self, String> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let (renderer, resources) = gpu::Renderer::new(
                device,
                queue,
                &gpu::RenderTargetConfig {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    width: 8,
                    height: 8,
                },
            );
            Self {
                renderer,
                resources,
                poisoned: false,
                reuse_scene,
                scene: None,
            }
        }))
        .map_err(|_| "Vello GPU initialization panicked".into())
    }
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        commands: &Commands,
        target: &wgpu::Texture,
    ) -> Result<(), String> {
        if self.poisoned {
            return Err("Vello GPU device needs recreation".into());
        }
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.render_inner(device, queue, commands, target)
        })) {
            Ok(result) => result,
            Err(_) => {
                self.poisoned = true;
                Err("Vello GPU rendering panicked".into())
            }
        }
    }
    fn render_inner(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        commands: &Commands,
        target: &wgpu::Texture,
    ) -> Result<(), String> {
        let width = u16::try_from(target.width()).map_err(|_| "Vello GPU width overflow")?;
        let height = u16::try_from(target.height()).map_err(|_| "Vello GPU height overflow")?;
        let mut cached = self
            .scene
            .take()
            .filter(|(size, _)| *size == (width, height))
            .map_or_else(
                || gpu::Scene::new(width, height),
                |(_, mut scene)| {
                    scene.reset();
                    scene
                },
            );
        let scene = &mut cached;
        let mut bindings = gpu::TextureBindings::new();
        for (index, command) in commands.iter().enumerate() {
            scene.reset_transform();
            scene.reset_paint_transform();
            scene.set_fill_rule(Fill::NonZero);
            match command {
                Command::Geometry(command, shadow) => {
                    scene.set_paint(color(command.color));
                    match command.kind {
                        DrawKind::Fill => scene.fill_path(&path(command)),
                        DrawKind::Stroke if command.stroke_width > 0 => {
                            scene.set_stroke(Stroke::new(command.stroke_width as f64));
                            scene.stroke_path(&path(command));
                        }
                        DrawKind::Shadow if shadow.blur > 0.0 => {
                            let r = command.rect;
                            let rect = KRect::new(
                                (r.left + shadow.offset_x) as f64,
                                (r.top + shadow.offset_y) as f64,
                                (r.right + shadow.offset_x) as f64,
                                (r.bottom + shadow.offset_y) as f64,
                            );
                            let radius = command
                                .radius
                                .max(0.0)
                                .min((rect.width().min(rect.height()) / 2.0) as f32);
                            scene.fill_blurred_rounded_rect(&rect, radius, shadow.blur);
                        }
                        _ => {}
                    }
                }
                Command::Text(TextPrimitive::Glyphs(run)) => {
                    if run.color >> 24 == 0 || run.glyphs.is_empty() {
                        continue;
                    }
                    scene.set_paint(color(run.color));
                    scene.set_transform(run.transform);
                    let mut builder = scene
                        .glyph_run(&mut self.resources, &run.font)
                        .font_size(run.size)
                        .hint(false)
                        .normalized_coords(&run.normalized_coords);
                    if let Some(transform) = run.glyph_transform {
                        builder = builder.glyph_transform(transform);
                    }
                    builder
                        .fill_glyphs(run.glyphs.iter().map(|g| glifo::Glyph {
                            id: g.id,
                            x: g.x,
                            y: g.y,
                        }))
                        .map_err(|e| e.to_string())?;
                }
                Command::Text(TextPrimitive::Outline(outline)) => {
                    if outline.color >> 24 != 0 && !outline.path.is_empty() {
                        scene.set_paint(color(outline.color));
                        scene.set_transform(outline.transform);
                        scene.set_fill_rule(outline.fill);
                        scene.fill_path(&outline.path);
                    }
                }
                Command::Text(TextPrimitive::Decoration(decoration)) => {
                    if decoration.color >> 24 != 0
                        && decoration.width > 0.0
                        && decoration.thickness > 0.0
                    {
                        scene.set_paint(color(decoration.color));
                        scene.set_transform(decoration.transform);
                        scene.fill_rect(&KRect::new(
                            0.0,
                            f64::from(decoration.offset),
                            f64::from(decoration.width),
                            f64::from(decoration.offset + decoration.thickness),
                        ));
                    }
                }
                Command::Image {
                    rect,
                    width,
                    height,
                    pixels,
                } => {
                    if *width > u16::MAX as u32 || *height > u16::MAX as u32 {
                        return Err("Vello GPU image dimensions overflow".into());
                    }
                    let texture = device.create_texture(&wgpu::TextureDescriptor {
                        label: Some("Rabbit Vello GPU status icon"),
                        size: wgpu::Extent3d {
                            width: *width,
                            height: *height,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: wgpu::TextureFormat::Bgra8Unorm,
                        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                        view_formats: &[],
                    });
                    queue.write_texture(
                        wgpu::TexelCopyTextureInfo {
                            texture: &texture,
                            mip_level: 0,
                            origin: wgpu::Origin3d::ZERO,
                            aspect: wgpu::TextureAspect::All,
                        },
                        pixels,
                        wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(*width * 4),
                            rows_per_image: Some(*height),
                        },
                        texture.size(),
                    );
                    let id = gpu::TextureId(index as u64);
                    bindings.insert(id, texture.create_view(&Default::default()));
                    scene.set_paint(gpu::Image {
                        image: gpu::ImageSource::external_texture(
                            id,
                            gpu::TextureRegion::Full,
                            true,
                        ),
                        sampler: Default::default(),
                    });
                    scene.set_transform(
                        Affine::translate((f64::from(rect.left), f64::from(rect.top)))
                            * Affine::scale_non_uniform(
                                f64::from(rect.right - rect.left) / f64::from(*width),
                                f64::from(rect.bottom - rect.top) / f64::from(*height),
                            ),
                    );
                    scene.fill_rect(&KRect::new(0.0, 0.0, f64::from(*width), f64::from(*height)));
                }
            }
        }
        let mut encoder = device.create_command_encoder(&Default::default());
        self.renderer
            .render(
                scene,
                &mut self.resources,
                &mut encoder,
                gpu::RenderTarget {
                    view: &target.create_view(&Default::default()),
                    depth_view: None,
                },
                &bindings,
                gpu::RenderOptions::default(),
            )
            .map_err(|e| e.to_string())?;
        queue.submit([encoder.finish()]);
        if self.reuse_scene && u32::from(width) * u32::from(height) <= 2 * 1024 * 1024 {
            self.scene = Some(((width, height), cached));
        }
        Ok(())
    }
}
