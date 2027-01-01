#![forbid(unsafe_code)]
//! Frontend-specific settings, independent of any native bridge.
use crate::ConfigRead;
use weasel_core::render_backend::{RenderBackend, RendererPriority, VelloGpuBackend};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RendererPreferences {
    pub mode: u8,
    pub priority: u8,
    pub vello: bool,
    pub gpu: String,
}
impl Default for RendererPreferences {
    fn default() -> Self {
        Self::from_config(None)
    }
}
impl RendererPreferences {
    pub(crate) fn from_config(config: Option<&dyn ConfigRead>) -> Self {
        let rabbit = config.filter(|config| {
            weasel_config::frontend_deploy::rabbit_version_valid(
                config
                    .string("rabbit_config_version")
                    .ok()
                    .flatten()
                    .as_deref(),
                config.string("config_version").ok().flatten().as_deref(),
            )
        });
        let read = |key| rabbit.and_then(|config| config.string(key).ok().flatten());
        let backend = RenderBackend::from_config(read(RenderBackend::KEY).as_deref());
        let gpu = VelloGpuBackend::from_config(read(VelloGpuBackend::KEY).as_deref());
        let priority = RendererPriority::from_config(read(RendererPriority::KEY).as_deref());
        #[cfg(feature = "independent-rendering")]
        let mode = {
            use weasel_core::render_backend::{
                D2dDevicePreference, DISABLE_RENDER_FALLBACK_KEY, INDEPENDENT_RENDERING_KEY,
                RENDERER_OWNED_PRESENTATION_KEY, independent_render_mode, independent_rendering,
                with_renderer_owned_mode,
            };
            if independent_rendering(read(INDEPENDENT_RENDERING_KEY).as_deref()) {
                with_renderer_owned_mode(
                    independent_render_mode(
                        backend,
                        gpu,
                        D2dDevicePreference::from_config(read(D2dDevicePreference::KEY).as_deref()),
                        independent_rendering(read(DISABLE_RENDER_FALLBACK_KEY).as_deref()),
                    ),
                    independent_rendering(read(RENDERER_OWNED_PRESENTATION_KEY).as_deref()),
                )
            } else {
                0
            }
        };
        #[cfg(not(feature = "independent-rendering"))]
        let mode = 0;
        Self {
            mode,
            priority: priority as u8,
            vello: backend == RenderBackend::Vello,
            gpu: gpu.as_config().into(),
        }
    }
}
