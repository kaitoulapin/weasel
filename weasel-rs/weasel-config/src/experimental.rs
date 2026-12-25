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
use weasel_core::render_backend::RenderBackend;
const GENERATOR: &str = "Weasel::Config";
pub(crate) fn render_backend(profile: &Profile) -> Result<RenderBackend> {
    let mut runtime = deployer::open(profile.settings()?)?;
    let settings = runtime.user_settings("rabbit", GENERATOR)?;
    Ok(RenderBackend::from_config(
        settings.string(RenderBackend::KEY)?.as_deref(),
    ))
}

pub(crate) fn set_render_backend(profile: &Profile, value: RenderBackend) -> Result<()> {
    let mut runtime = deployer::open(profile.settings()?)?;
    deployer::frontend::write_changes(
        &mut runtime,
        profile,
        &[(RenderBackend::KEY.into(), value.as_config().into())],
    )?;
    configuration::deploy_saved_patch(&mut runtime, profile, SavedPatch::Frontend, |runtime| {
        let settings = runtime.user_settings("rabbit", GENERATOR)?;
        Ok(settings.string(RenderBackend::KEY)?.as_deref() == Some(value.as_config()))
    })
}
