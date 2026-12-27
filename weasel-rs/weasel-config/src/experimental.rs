//! Rabbit-only experimental configuration; frontend patches are committed
//! separately from input policy, theme fields, and scheme ordering.
use crate::{
    config::Result,
    deployer::{
        self,
        configuration::{self, SavedPatch},
        profile::Profile,
    },
};
use weasel_core::render_backend::{
    D2dDevicePreference, DISABLE_RENDER_FALLBACK_KEY, INDEPENDENT_RENDERING_KEY,
    RENDERER_OWNED_PRESENTATION_KEY, RenderBackend, RendererPriority, VelloGpuBackend,
    independent_rendering,
};

/// Configuration-tool snapshot; availability belongs to the selected frontend,
/// not to the renderer's platform-independent backend types.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RenderPreferences {
    pub independent_rendering: bool,
    pub renderer_owned_presentation: bool,
    pub disable_render_fallback: bool,
    pub renderer: RenderBackend,
    pub gpu: VelloGpuBackend,
    pub d2d_device: D2dDevicePreference,
    pub renderer_priority: RendererPriority,
    pub rabbit_available: bool,
}
const GENERATOR: &str = "Weasel::Config";

pub(crate) fn read(profile: &Profile) -> Result<RenderPreferences> {
    let mut runtime = deployer::open(profile.settings()?)?;
    let id = deployer::frontend::effective_id(&mut runtime, profile)?;
    if id != "rabbit" {
        return Ok(RenderPreferences::default());
    }
    let settings = runtime.user_settings(id, GENERATOR)?;
    Ok(RenderPreferences {
        rabbit_available: true,
        renderer_priority: RendererPriority::from_config(
            settings.string(RendererPriority::KEY)?.as_deref(),
        ),
        independent_rendering: independent_rendering(
            settings.string(INDEPENDENT_RENDERING_KEY)?.as_deref(),
        ),
        renderer_owned_presentation: independent_rendering(
            settings.string(RENDERER_OWNED_PRESENTATION_KEY)?.as_deref(),
        ),
        disable_render_fallback: independent_rendering(
            settings.string(DISABLE_RENDER_FALLBACK_KEY)?.as_deref(),
        ),
        renderer: RenderBackend::from_config(settings.string(RenderBackend::KEY)?.as_deref()),
        gpu: VelloGpuBackend::from_config(settings.string(VelloGpuBackend::KEY)?.as_deref()),
        d2d_device: D2dDevicePreference::from_config(
            settings.string(D2dDevicePreference::KEY)?.as_deref(),
        ),
    })
}

pub(crate) fn set_independent_rendering(profile: &Profile, value: bool) -> Result<()> {
    set(
        profile,
        INDEPENDENT_RENDERING_KEY,
        if value { "true" } else { "false" },
    )
}

pub(crate) fn set_renderer_owned_presentation(profile: &Profile, value: bool) -> Result<()> {
    set(
        profile,
        RENDERER_OWNED_PRESENTATION_KEY,
        if value { "true" } else { "false" },
    )
}
pub(crate) fn set_disable_render_fallback(profile: &Profile, value: bool) -> Result<()> {
    set(
        profile,
        DISABLE_RENDER_FALLBACK_KEY,
        if value { "true" } else { "false" },
    )
}

pub(crate) fn set_render_backend(profile: &Profile, value: RenderBackend) -> Result<()> {
    set(profile, RenderBackend::KEY, value.as_config())
}

pub(crate) fn set_vello_gpu_backend(profile: &Profile, value: VelloGpuBackend) -> Result<()> {
    set(profile, VelloGpuBackend::KEY, value.as_config())
}

pub(crate) fn set_d2d_device_preference(
    profile: &Profile,
    value: D2dDevicePreference,
) -> Result<()> {
    set(profile, D2dDevicePreference::KEY, value.as_config())
}

pub(crate) fn set_renderer_priority(profile: &Profile, value: RendererPriority) -> Result<()> {
    set(profile, RendererPriority::KEY, value.as_config())
}

fn set(profile: &Profile, key: &str, value: &str) -> Result<()> {
    let mut runtime = deployer::open(profile.settings()?)?;
    if deployer::frontend::effective_id(&mut runtime, profile)? != "rabbit" {
        return Err(crate::config::Error::RabbitUnavailable);
    }
    {
        let mut settings = runtime.user_settings("rabbit", GENERATOR)?;
        settings.set_string(key, value)?;
        settings.save()?;
    }
    configuration::deploy_saved_patch(&mut runtime, profile, SavedPatch::RabbitRender, |runtime| {
        let settings = deployer::frontend::effective_settings(runtime, profile)?;
        Ok(settings.string(key)?.as_deref() == Some(value))
    })
}
