pub(crate) mod cli;
#[cfg(all(windows, feature = "config-api"))]
pub(crate) mod configuration;
#[cfg(all(windows, feature = "windows-ipc"))]
pub(crate) mod ipc;
#[cfg(all(windows, feature = "windows-ipc"))]
pub(crate) mod maintenance;
#[cfg(all(windows, feature = "windows-ipc"))]
pub(crate) mod process;
#[cfg(all(windows, feature = "config-api"))]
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

pub fn deploy_workspace(runtime: &mut Deployer) -> Result<()> {
    // The existing command always attempts the frontend configuration after
    // deploying the workspace, even when the first native task returns false.
    let workspace = runtime.deploy_workspace();
    let frontend = runtime.deploy_config_file("weasel.yaml", "config_version");
    workspace?;
    frontend?;
    Ok(())
}

pub fn sync_user_data(runtime: &mut Deployer) -> Result<bool> {
    runtime.sync_user_data()
}

pub fn user_dictionaries(settings: Settings<'_>) -> Result<Vec<String>> {
    open_for_dictionary(settings)?.user_dictionaries()
}

pub fn backup_user_dictionary(settings: Settings<'_>, name: &str) -> Result<PathBuf> {
    open_for_dictionary(settings)?.backup_user_dictionary(name)
}

pub enum Transfer<'a> {
    Restore(&'a str),
    Export { name: &'a str, file: &'a str },
    Import { name: &'a str, file: &'a str },
}

pub fn transfer(settings: Settings<'_>, operation: Transfer<'_>) -> Result<Option<usize>> {
    let mut deployer = open_for_dictionary(settings)?;
    match operation {
        Transfer::Restore(file) => {
            deployer.restore_user_dictionary(file)?;
            Ok(None)
        }
        Transfer::Export { name, file } => deployer.export_user_dictionary(name, file).map(Some),
        Transfer::Import { name, file } => deployer.import_user_dictionary(name, file).map(Some),
    }
}
