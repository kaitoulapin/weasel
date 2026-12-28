//! Input-policy settings are independent of style presets and scheme ordering.
use crate::{
    config::{Error, Result},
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
    pub discard_preedit_on_external_termination: bool,
    /// Whether the deployed Rabbit overlay is active.
    pub rabbit_available: bool,
}

impl InputBehavior {
    pub fn supports(self, option: BehaviorOption) -> bool {
        option == BehaviorOption::GlobalAscii || self.rabbit_available
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BehaviorOption {
    GlobalAscii,
    GlobalSchema,
    DiscardExternalPreedit,
}

impl BehaviorOption {
    fn key(self) -> &'static str {
        match self {
            Self::GlobalAscii => "global_ascii",
            Self::GlobalSchema => "global_schema",
            Self::DiscardExternalPreedit => "discard_preedit_on_external_termination",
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
    let id = deployer::frontend::effective_id(&mut runtime, profile)?;
    let settings = runtime.user_settings(id, "Weasel::Config")?;
    Ok(InputBehavior {
        rabbit_available: id == "rabbit",
        global_ascii: enabled(&settings, "global_ascii")?,
        global_schema: enabled(&settings, "global_schema")?,
        discard_preedit_on_external_termination: id == "rabbit"
            && enabled(&settings, "discard_preedit_on_external_termination")?,
    })
}

pub(crate) fn set(profile: &Profile, option: BehaviorOption, value: bool) -> Result<()> {
    let mut runtime = deployer::open(profile.settings()?)?;
    let key = option.key();
    {
        let id = deployer::frontend::effective_id(&mut runtime, profile)?;
        if option != BehaviorOption::GlobalAscii && id != "rabbit" {
            return Err(Error::RabbitUnavailable);
        }
        let settings = runtime.user_settings(id, "Weasel::Config")?;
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
