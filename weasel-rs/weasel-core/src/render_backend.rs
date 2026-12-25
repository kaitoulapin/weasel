//! Rabbit's global renderer preference; independent of IPC and UIStyle.
pub const INDEPENDENT_RENDERING_KEY: &str = "experimental/independent_rendering";
pub fn independent_rendering(value: Option<&str>) -> bool {
    value.is_some_and(|value| value.eq_ignore_ascii_case("true"))
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RenderBackend {
    #[default]
    D2d,
    Vello,
}
impl RenderBackend {
    pub const KEY: &str = "experimental/render_backend";
    pub fn from_config(value: Option<&str>) -> Self {
        if value == Some("vello") {
            Self::Vello
        } else {
            Self::D2d
        }
    }
    pub const fn as_config(self) -> &'static str {
        match self {
            Self::D2d => "d2d",
            Self::Vello => "vello",
        }
    }
}
/// GPU API used by Vello, not a separate candidate renderer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VelloGpuBackend {
    #[default]
    Auto,
    Dx12,
    Vulkan,
}
impl VelloGpuBackend {
    pub const KEY: &str = "experimental/vello_gpu_backend";
    pub fn from_config(value: Option<&str>) -> Self {
        match value {
            Some("dx12") => Self::Dx12,
            Some("vulkan") => Self::Vulkan,
            _ => Self::Auto,
        }
    }
    pub const fn as_config(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Dx12 => "dx12",
            Self::Vulkan => "vulkan",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gpu_backend_round_trips_and_defaults_to_auto() {
        for backend in [
            VelloGpuBackend::Auto,
            VelloGpuBackend::Dx12,
            VelloGpuBackend::Vulkan,
        ] {
            assert_eq!(
                VelloGpuBackend::from_config(Some(backend.as_config())),
                backend
            );
        }
        for value in [None, Some(""), Some("other")] {
            assert_eq!(VelloGpuBackend::from_config(value), VelloGpuBackend::Auto);
        }
        assert_eq!(RenderBackend::default(), RenderBackend::D2d);
    }
    #[test]
    fn missing_or_unknown_backend_keeps_d2d() {
        for value in [None, Some("d2d"), Some("unknown"), Some("")] {
            assert_eq!(RenderBackend::from_config(value), RenderBackend::D2d);
        }
        assert_eq!(
            RenderBackend::from_config(Some("vello")),
            RenderBackend::Vello
        );
    }
}
