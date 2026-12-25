//! Input-policy settings are independent of style presets and scheme ordering.
use crate::{
    config::Result,
    deployer::{
        self,
        configuration::{self, SavedPatch},
        profile::Profile,
    },
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InputBehavior {
    pub global_ascii: bool,
    pub global_schema: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BehaviorOption {
    GlobalAscii,
    GlobalSchema,
}

impl BehaviorOption {
    fn key(self) -> &'static str {
        match self {
            Self::GlobalAscii => "global_ascii",
            Self::GlobalSchema => "global_schema",
        }
    }
}

fn enabled(settings: &rime_api::UserSettings<'_>, key: &str) -> Result<bool> {
    // Match librime's case-insensitive true/false scalar conversion.
    Ok(settings
        .string(key)?
        .is_some_and(|value| value.eq_ignore_ascii_case("true")))
}

pub(crate) fn read(profile: &Profile) -> Result<InputBehavior> {
    let mut runtime = deployer::open(profile.settings()?)?;
    let settings = deployer::frontend::effective_settings(&mut runtime, profile)?;
    Ok(InputBehavior {
        global_ascii: enabled(&settings, "global_ascii")?,
        global_schema: enabled(&settings, "global_schema")?,
    })
}

pub(crate) fn set(profile: &Profile, option: BehaviorOption, value: bool) -> Result<()> {
    let mut runtime = deployer::open(profile.settings()?)?;
    let key = option.key();
    {
        let settings = deployer::frontend::effective_settings(&mut runtime, profile)?;
        if enabled(&settings, key)? == value {
            return Ok(());
        }
    }
    deployer::frontend::write_changes(&mut runtime, profile, &[(key.into(), value.to_string())])?;
    configuration::deploy_saved_patch(&mut runtime, profile, SavedPatch::Frontend, |runtime| {
        let settings = deployer::frontend::effective_settings(runtime, profile)?;
        Ok(enabled(&settings, key)? == value)
    })
}
