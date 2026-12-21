#![deny(unsafe_op_in_unsafe_fn)]

mod deployer;
mod ffi;

// The Cargo binary and native parity tests use the same command parser.
#[cfg(all(windows, feature = "deployer-exe"))]
#[doc(hidden)]
pub mod deployer_entry {
    pub use crate::deployer::cli::Action;
    pub use crate::deployer::process::{Exclusive, Sta};
    pub use crate::ffi::deployer_cli::weasel_deployer_parse_cli as parse_cli;
}

#[cfg(all(windows, feature = "deploy-cli"))]
#[doc(hidden)]
pub mod deploy_cli {
    pub use crate::deployer::configuration::{
        ThemeSlot, Themes, schemas, set_schemas, set_theme, themes,
    };
    pub use crate::deployer::maintenance::Maintenance;
    pub use crate::deployer::process::Exclusive;
    pub use crate::deployer::profile::{Profile, pipe_name, version};
    pub use crate::deployer::{
        Transfer, backup_user_dictionary, deploy_workspace, open, sync_user_data, transfer,
        user_dictionaries,
    };
}
