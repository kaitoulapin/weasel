//! GPU-only presentation. The platform owns the native composition visual.
use super::{VelloGpu, VelloScene, wgpu};

const PREMULTIPLY: &str = r"
@group(0) @binding(0) var source: texture_2d<f32>;

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let x = f32((index << 1u) & 2u);
    let y = f32(index & 2u);
    return vec4<f32>(2.0 * x - 1.0, 1.0 - 2.0 * y, 0.0, 1.0);
}

@fragment
fn fragment(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(position.xy);
    if any(pixel >= vec2<i32>(textureDimensions(source))) {
        return vec4<f32>(0.0);
    }
    let rgba = textureLoad(source, pixel, 0);
    return vec4<f32>(rgba.rgb * rgba.a, rgba.a);
}
";

// Keep platform/driver failures inside the experimental backend. The
// synchronous scope reports API errors, not GPU completion, so the happy path
// does not wait for a staging buffer or a device-idle fence.
pub(super) fn checked<T>(
    device: &wgpu::Device,
    operation: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let oom = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
    let internal = device.push_error_scope(wgpu::ErrorFilter::Internal);
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let result = operation();
    let validation = pollster::block_on(validation.pop());
    let internal = pollster::block_on(internal.pop());
    let oom = pollster::block_on(oom.pop());
    if let Some(error) = validation.or(internal).or(oom) {
        return Err(error.to_string());
    }
    result
}

fn validate_dimensions(gpu: &VelloGpu, width: u32, height: u32) -> Result<(), String> {
    let max = gpu.device.limits().max_texture_dimension_2d;
    if width == 0 || height == 0 || width > max || height > max {
        return Err("Invalid Vello presentation dimensions".into());
    }
    Ok(())
}

struct Premultiply(wgpu::RenderPipeline);
impl Premultiply {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat, premultiplied: bool) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Rabbit premultiplied presentation"),
            source: wgpu::ShaderSource::Wgsl(if premultiplied {
                PREMULTIPLY.replace("rgba.rgb * rgba.a", "rgba.rgb").into()
            } else {
                PREMULTIPLY.into()
            }),
        });
        Self(
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("Rabbit premultiplied presentation"),
                layout: None,
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vertex"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fragment"),
                    compilation_options: Default::default(),
                    targets: &[Some(format.into())],
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            }),
        )
    }

    fn encode(&self, gpu: &VelloGpu, source: &wgpu::Texture, target: &wgpu::Texture) {
        let source = source.create_view(&Default::default());
        let target = target.create_view(&Default::default());
        let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Rabbit presentation source"),
            layout: &self.0.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&source),
            }],
        });
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.0);
            pass.set_bind_group(0, &group, &[]);
            pass.draw(0..3, 0..1);
        }
        gpu.queue.submit([encoder.finish()]);
    }
}

/// A wgpu-owned swapchain. Vello writes straight RGBA to its storage texture;
/// a single GPU render pass converts it into a premultiplied BGRA surface.
pub struct GpuPresenter {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    conversion: Premultiply,
    needs_configure: bool,
}
impl GpuPresenter {
    pub fn new(
        gpu: &VelloGpu,
        surface: wgpu::Surface<'static>,
        width: u32,
        height: u32,
    ) -> Result<Self, String> {
        Self::with_alpha(
            gpu,
            surface,
            width,
            height,
            wgpu::CompositeAlphaMode::PreMultiplied,
        )
    }
    /// The platform must have configured its native compositor to inherit
    /// premultiplied alpha (e.g. the Windows glass client area).
    pub fn new_inherited_alpha(
        gpu: &VelloGpu,
        surface: wgpu::Surface<'static>,
        width: u32,
        height: u32,
    ) -> Result<Self, String> {
        Self::with_alpha(
            gpu,
            surface,
            width,
            height,
            wgpu::CompositeAlphaMode::Inherit,
        )
    }
    fn with_alpha(
        gpu: &VelloGpu,
        surface: wgpu::Surface<'static>,
        width: u32,
        height: u32,
        alpha_mode: wgpu::CompositeAlphaMode,
    ) -> Result<Self, String> {
        validate_dimensions(gpu, width, height)?;
        let caps = surface.get_capabilities(&gpu.adapter);
        let format = wgpu::TextureFormat::Bgra8Unorm;
        if !caps.formats.contains(&format) || !caps.alpha_modes.contains(&alpha_mode) {
            return Err("Transparent BGRA presentation unsupported".into());
        }
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width,
            height,
            present_mode: wgpu::PresentMode::Fifo,
            desired_maximum_frame_latency: 2,
            alpha_mode,
            view_formats: vec![],
        };
        let conversion = checked(&gpu.device, || {
            surface.configure(&gpu.device, &config);
            Ok(Premultiply::new(
                &gpu.device,
                format,
                gpu.source_is_premultiplied(),
            ))
        })?;
        Ok(Self {
            surface,
            config,
            conversion,
            needs_configure: false,
        })
    }
    pub fn draw(
        &mut self,
        gpu: &mut VelloGpu,
        scene: &VelloScene,
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        self.draw_retained(gpu, scene, (width, height), (width, height))
    }

    /// Keep the composition surface capacity stable, but only run Vello on
    /// actual frame pixels; the premultiplication pass clears unused capacity.
    pub fn draw_retained(
        &mut self,
        gpu: &mut VelloGpu,
        scene: &VelloScene,
        extent: (u32, u32),
        capacity: (u32, u32),
    ) -> Result<(), String> {
        let (width, height) = capacity;
        validate_dimensions(gpu, width, height)?;
        validate_dimensions(gpu, extent.0, extent.1)?;
        if extent.0 > width || extent.1 > height {
            return Err("Vello frame exceeds surface capacity".into());
        }
        let device = gpu.device.clone();
        checked(&device, || {
            if self.needs_configure || self.config.width != width || self.config.height != height {
                self.config.width = width;
                self.config.height = height;
                self.surface.configure(&device, &self.config);
                self.needs_configure = false;
            }
            let acquire = || self.surface.get_current_texture();
            let frame = match acquire() {
                wgpu::CurrentSurfaceTexture::Success(frame) => frame,
                wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                    self.needs_configure = true;
                    frame
                }
                wgpu::CurrentSurfaceTexture::Outdated => {
                    self.surface.configure(&device, &self.config);
                    match acquire() {
                        wgpu::CurrentSurfaceTexture::Success(frame) => frame,
                        wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                            self.needs_configure = true;
                            frame
                        }
                        status => return Err(format!("Vello surface acquisition: {status:?}")),
                    }
                }
                status => return Err(format!("Vello surface acquisition: {status:?}")),
            };
            let texture = gpu.render_texture(scene, extent.0, extent.1)?;
            self.conversion.encode(gpu, &texture, &frame.texture);
            gpu.queue.present(frame);
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use weasel_core::{
        candidate::{
            layout::Rect,
            scene::{DrawCommand, DrawKind},
        },
        render_backend::VelloGpuBackend,
    };

    #[test]
    fn gpu_premultiplication_matches_reference_readback() {
        let mut gpu = VelloGpu::new(VelloGpuBackend::Auto).expect("GPU adapter");
        let mut scene = VelloScene::default();
        for (left, color) in [
            (1, 0x80037fff),
            (6, 0xff928513),
            (11, 0x0100ffff),
            (16, 0x7fefab25),
        ] {
            scene.geometry(
                &DrawCommand {
                    kind: DrawKind::Fill,
                    rect: Rect {
                        left,
                        top: 1,
                        right: left + 5,
                        bottom: 9,
                    },
                    color,
                    ..Default::default()
                },
                &super::super::Shadow {
                    offset_x: 0,
                    offset_y: 0,
                    blur: 0.0,
                },
            );
        }
        let input = gpu.render_texture(&scene, 24, 12).unwrap();
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("GPU premultiplied comparison"),
            size: input.size(),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Bgra8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        Premultiply::new(&gpu.device, target.format(), gpu.source_is_premultiplied())
            .encode(&gpu, &input, &target);
        let expected = gpu.read_pixels(&input, true).unwrap();
        let actual = gpu.read_pixels(&target, false).unwrap();
        assert_eq!(actual, expected);
        // A retained surface must not stretch, repeat edge colors or expose
        // uninitialized pixels beyond this candidate's actual raster extent.
        let retained = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Retained capacity"),
            size: wgpu::Extent3d {
                width: 32,
                height: 20,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Bgra8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        Premultiply::new(
            &gpu.device,
            retained.format(),
            gpu.source_is_premultiplied(),
        )
        .encode(&gpu, &input, &retained);
        let larger = gpu.read_pixels(&retained, false).unwrap();
        for y in 0..20usize {
            for x in 0..32usize {
                let pixel = &larger[(y * 32 + x) * 4..(y * 32 + x + 1) * 4];
                if x < 24 && y < 12 {
                    assert_eq!(pixel, &expected[(y * 24 + x) * 4..(y * 24 + x + 1) * 4]);
                } else {
                    assert_eq!(pixel, &[0, 0, 0, 0]);
                }
            }
        }
    }
}
