//! Rabbit's global renderer preference; independent of IPC and UIStyle.
pub const INDEPENDENT_RENDERING_KEY: &str = "experimental/independent_rendering";
pub const DISABLE_RENDER_FALLBACK_KEY: &str = "experimental/disable_render_fallback";
pub const RENDERER_OWNED_PRESENTATION_KEY: &str = "experimental/renderer_owned_presentation";
const OWNED_OFFSET: u8 = 16;

/// Preserve the existing IPC values; only the explicit experimental mode uses the new range.
pub fn renderer_owned_mode(mode: u8) -> bool {
    mode.checked_sub(OWNED_OFFSET)
        .is_some_and(|base| (1..=10).contains(&base))
}
pub fn with_renderer_owned_mode(mode: u8, owned: bool) -> u8 {
    if owned && (1..=10).contains(&mode) {
        mode + OWNED_OFFSET
    } else {
        mode
    }
}

/// Compact optional IPC extension: 0 legacy, 1 independent D2D,
/// 2/3/4 independent Vello Auto/DX12/Vulkan; 5–8 disable fallback.
/// 9/10 independent D2D CPU-first, with 10 disabling fallback.
pub fn independent_render_mode(
    renderer: RenderBackend,
    gpu: VelloGpuBackend,
    d2d: D2dDevicePreference,
    strict: bool,
) -> u8 {
    if renderer == RenderBackend::D2d && d2d == D2dDevicePreference::CpuFirst {
        return if strict { 10 } else { 9 };
    }
    let base = match (renderer, gpu) {
        (RenderBackend::D2d, _) => 1,
        (RenderBackend::Vello, VelloGpuBackend::Auto) => 2,
        (RenderBackend::Vello, VelloGpuBackend::Dx12) => 3,
        (RenderBackend::Vello, VelloGpuBackend::Vulkan) => 4,
    };
    base + if strict { 4 } else { 0 }
}
pub fn decode_independent_mode(mode: u8) -> Option<(u8, bool)> {
    let mode = if renderer_owned_mode(mode) {
        mode - OWNED_OFFSET
    } else {
        mode
    };
    match mode {
        1..=4 => Some((mode, false)),
        5..=8 => Some((mode - 4, true)),
        9 => Some((9, false)),
        10 => Some((9, true)),
        _ => None,
    }
}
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
/// Scheduling class of the dedicated renderer process, not the input host.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RendererPriority {
    #[default]
    AboveNormal = 0,
    Normal = 1,
    High = 2,
}
impl RendererPriority {
    pub const KEY: &str = "experimental/renderer_priority";
    pub fn from_config(value: Option<&str>) -> Self {
        match value {
            Some("normal") => Self::Normal,
            Some("high") => Self::High,
            _ => Self::AboveNormal,
        }
    }
    pub const fn as_config(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::AboveNormal => "above_normal",
            Self::High => "high",
        }
    }
    pub const fn from_code(code: u8) -> Self {
        match code {
            1 => Self::Normal,
            2 => Self::High,
            _ => Self::AboveNormal,
        }
    }
}

/// Device initialization order for the independent Direct2D renderer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum D2dDevicePreference {
    GpuFirst,
    #[default]
    CpuFirst,
}
impl D2dDevicePreference {
    pub const KEY: &str = "experimental/d2d_device_preference";
    pub fn from_config(value: Option<&str>) -> Self {
        if value == Some("gpu_first") {
            Self::GpuFirst
        } else {
            Self::CpuFirst
        }
    }
    pub const fn as_config(self) -> &'static str {
        match self {
            Self::GpuFirst => "gpu_first",
            Self::CpuFirst => "cpu_first",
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
    fn priority_round_trips_and_excludes_realtime() {
        for value in [
            RendererPriority::Normal,
            RendererPriority::AboveNormal,
            RendererPriority::High,
        ] {
            assert_eq!(
                RendererPriority::from_config(Some(value.as_config())),
                value
            );
            assert_eq!(RendererPriority::from_code(value as u8), value);
        }
        for value in [None, Some(""), Some("realtime"), Some("unknown")] {
            assert_eq!(
                RendererPriority::from_config(value),
                RendererPriority::AboveNormal
            );
        }
    }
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
    fn d2d_device_defaults_to_warp_and_preserves_explicit_choices() {
        assert_eq!(
            D2dDevicePreference::default(),
            D2dDevicePreference::CpuFirst
        );
        for value in [None, Some(""), Some("unknown")] {
            assert_eq!(
                D2dDevicePreference::from_config(value),
                D2dDevicePreference::CpuFirst
            );
        }
        for (device, mode) in [
            (D2dDevicePreference::CpuFirst, 9),
            (D2dDevicePreference::GpuFirst, 1),
        ] {
            assert_eq!(
                D2dDevicePreference::from_config(Some(device.as_config())),
                device
            );
            assert_eq!(
                independent_render_mode(RenderBackend::D2d, VelloGpuBackend::Auto, device, false),
                mode
            );
        }
    }
    #[test]
    fn renderer_owned_modes_are_disjoint_and_preserve_old_wire_values() {
        for mode in 1..=10 {
            let owned = with_renderer_owned_mode(mode, true);
            assert_eq!(owned, mode + 16);
            assert!(renderer_owned_mode(owned));
            assert_eq!(
                decode_independent_mode(owned),
                decode_independent_mode(mode)
            );
            assert!(!renderer_owned_mode(mode));
            assert_eq!(with_renderer_owned_mode(mode, false), mode);
        }
        for mode in [0, 11, 16, 27, 255] {
            assert!(!renderer_owned_mode(mode));
            assert_eq!(with_renderer_owned_mode(mode, true), mode);
            assert_eq!(decode_independent_mode(mode), None);
        }
    }
    #[test]
    fn strict_modes_preserve_renderer_selection() {
        for (renderer, gpu, expected) in [
            (RenderBackend::D2d, VelloGpuBackend::Vulkan, 1),
            (RenderBackend::Vello, VelloGpuBackend::Auto, 2),
            (RenderBackend::Vello, VelloGpuBackend::Dx12, 3),
            (RenderBackend::Vello, VelloGpuBackend::Vulkan, 4),
        ] {
            for strict in [false, true] {
                assert_eq!(
                    decode_independent_mode(independent_render_mode(
                        renderer,
                        gpu,
                        D2dDevicePreference::GpuFirst,
                        strict
                    )),
                    Some((expected, strict))
                );
            }
        }
        assert_eq!(decode_independent_mode(0), None);
        assert_eq!(decode_independent_mode(11), None);
        for strict in [false, true] {
            assert_eq!(
                decode_independent_mode(independent_render_mode(
                    RenderBackend::D2d,
                    VelloGpuBackend::Auto,
                    D2dDevicePreference::CpuFirst,
                    strict
                )),
                Some((9, strict))
            );
        }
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
