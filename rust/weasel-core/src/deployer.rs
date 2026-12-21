use std::path::PathBuf;

use rime_api::{Deployer, Traits, errors::Result};

pub(super) struct Settings<'a> {
    pub shared_data_dir: &'a str,
    pub user_data_dir: &'a str,
    pub log_dir: &'a str,
    pub distribution_name: &'a str,
    pub distribution_code_name: &'a str,
    pub distribution_version: &'a str,
    pub app_name: &'a str,
}

/// Mirrors the existing CLI setup, including the best-effort update of
/// installation metadata, without starting librime's input service.
fn open(settings: Settings<'_>) -> Result<Deployer> {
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
    let mut deployer = Deployer::new(traits)?;
    let _ = deployer.update_installation();
    Ok(deployer)
}

pub(super) fn user_dictionaries(settings: Settings<'_>) -> Result<Vec<String>> {
    open(settings)?.user_dictionaries()
}

pub(super) fn backup_user_dictionary(settings: Settings<'_>, name: &str) -> Result<PathBuf> {
    open(settings)?.backup_user_dictionary(name)
}

pub(super) enum Transfer<'a> {
    Restore(&'a str),
    Export { name: &'a str, file: &'a str },
    Import { name: &'a str, file: &'a str },
}

pub(super) fn transfer(settings: Settings<'_>, operation: Transfer<'_>) -> Result<Option<usize>> {
    let mut deployer = open(settings)?;
    match operation {
        Transfer::Restore(file) => {
            deployer.restore_user_dictionary(file)?;
            Ok(None)
        }
        Transfer::Export { name, file } => deployer.export_user_dictionary(name, file).map(Some),
        Transfer::Import { name, file } => deployer.import_user_dictionary(name, file).map(Some),
    }
}
