pub(crate) mod configuration;
pub(crate) mod frontend;
pub(crate) mod maintenance;
pub(crate) mod process;
pub(crate) mod profile;

use std::path::PathBuf;

use rime_api::{Deployer, Traits, errors::Result};

pub struct Settings<'a> {
    pub shared_data_dir: &'a str,
    pub user_data_dir: &'a str,
    pub log_dir: &'a str,
    pub distribution_name: &'a str,
    pub distribution_code_name: &'a str,
    pub distribution_version: &'a str,
    pub app_name: &'a str,
}

/// Applies Weasel's paths without starting librime's input service.
pub fn open(settings: Settings<'_>) -> Result<Deployer> {
    let mut traits = Traits::new();
    traits
        .set_shared_data_dir(settings.shared_data_dir)?
        .set_prebuilt_data_dir(settings.shared_data_dir)?
        .set_user_data_dir(settings.user_data_dir)?
        .set_log_dir(settings.log_dir)?
        .set_distribution_name(settings.distribution_name)?
        .set_distribution_code_name(settings.distribution_code_name)?
        .set_distribution_version(settings.distribution_version)?
        .set_app_name(settings.app_name)?;
    Deployer::new(traits)
}

pub(super) fn open_for_dictionary(settings: Settings<'_>) -> Result<Deployer> {
    let mut deployer = open(settings)?;
    let _ = deployer.update_installation();
    Ok(deployer)
}

pub fn deploy_workspace(
    runtime: &mut Deployer,
    profile: &profile::Profile,
) -> crate::config::Result<()> {
    // The existing command always attempts the frontend configuration after
    // deploying the workspace, even when the first native task returns false.
    let workspace = runtime.deploy_workspace();
    let frontend = frontend::deploy(runtime, profile);
    workspace?;
    if !frontend? {
        return Err(crate::config::Error::DeploymentFailed {
            patch: "rabbit.yaml",
        });
    }
    Ok(())
}

pub fn sync_user_data(runtime: &mut Deployer) -> Result<bool> {
    runtime.sync_user_data()
}

pub fn backup_user_dictionary(settings: Settings<'_>, name: &str) -> Result<PathBuf> {
    open_for_dictionary(settings)?.backup_user_dictionary(name)
}
