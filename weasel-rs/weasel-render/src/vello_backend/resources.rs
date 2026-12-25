//! Bounded reuse of the Vello intermediate texture and compatibility staging
//! buffer. Nothing is mapped or copied on the DirectComposition GPU path.
use super::wgpu;
const RETAIN_LIMIT: u64 = 8 * 1024 * 1024;
pub(super) struct FrameResources {
    enabled: bool,
    texture: Option<wgpu::Texture>,
    readback: Option<wgpu::Buffer>,
}
impl FrameResources {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            texture: None,
            readback: None,
        }
    }
    pub fn enabled(&self) -> bool {
        self.enabled
    }
    pub fn texture(
        &mut self,
        device: &wgpu::Device,
        size: wgpu::Extent3d,
        usage: wgpu::TextureUsages,
    ) -> wgpu::Texture {
        if let Some(texture) = self.texture.as_ref()
            && texture.size() == size
            && texture.usage() == usage
        {
            return texture.clone();
        }
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Rabbit Vello intermediate"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage,
            view_formats: &[],
        });
        self.texture =
            if self.enabled && u64::from(size.width) * u64::from(size.height) * 4 <= RETAIN_LIMIT {
                Some(texture.clone())
            } else {
                None
            };
        texture
    }
    pub fn take_readback(&mut self, device: &wgpu::Device, size: u64) -> wgpu::Buffer {
        if let Some(buffer) = self.readback.take()
            && buffer.size() >= size
        {
            return buffer;
        }
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Rabbit Vello readback"),
            size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        })
    }
    pub fn recycle_readback(&mut self, buffer: wgpu::Buffer) {
        if self.enabled && buffer.size() <= RETAIN_LIMIT {
            self.readback = Some(buffer);
        }
    }
}

/// A/B controls are only available in the experimental Vello GPU build.
/// They are not persisted in the user's configuration.
pub(super) fn reuse_enabled() -> bool {
    !cfg!(feature = "vello_gpu")
        || std::env::var_os("WEASEL_VELLO_TUNING").as_deref()
            != Some(std::ffi::OsStr::new("baseline"))
}
pub(super) fn memory_hint(sparse: bool, backend: wgpu::Backend) -> wgpu::MemoryHints {
    if cfg!(feature = "vello_gpu")
        && let Ok(value) = std::env::var("WEASEL_VELLO_MEMORY_BLOCKS")
        && let Some((min, max)) = value.split_once(':')
        && let (Ok(min), Ok(max)) = (min.parse::<u64>(), max.parse::<u64>())
        && (4..=256).contains(&min)
        && (min..=256).contains(&max)
    {
        return wgpu::MemoryHints::Manual {
            suballocated_device_memory_block_size: (min * 1024 * 1024)..(max * 1024 * 1024),
        };
    }
    // Smaller blocks consistently saved 12 MiB on Sparse/Vulkan without
    // hurting warm frames. DX12's cold-init variance increased, so preserve
    // its upstream MemoryUsage policy and keep Classic's large-buffer policy.
    if sparse
        && backend == wgpu::Backend::Vulkan
        && reuse_enabled()
        && std::env::var_os("WEASEL_VELLO_MEMORY_BLOCKS").is_none()
    {
        return wgpu::MemoryHints::Manual {
            suballocated_device_memory_block_size: (4 * 1024 * 1024)..(16 * 1024 * 1024),
        };
    }
    wgpu::MemoryHints::MemoryUsage
}
pub(super) fn init_threads() -> Option<std::num::NonZeroUsize> {
    if cfg!(feature = "vello_gpu")
        && let Ok(value) = std::env::var("WEASEL_VELLO_INIT_THREADS")
    {
        return value
            .parse::<usize>()
            .ok()
            .filter(|n| (1..=32).contains(n))
            .and_then(std::num::NonZeroUsize::new);
    }
    None
}
