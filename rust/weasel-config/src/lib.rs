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

#[cfg(all(windows, feature = "config-api"))]
mod config;

#[cfg(all(windows, feature = "config-api"))]
mod style;
#[cfg(all(windows, feature = "config-api"))]
mod theme;

#[cfg(all(windows, feature = "config-api"))]
pub use style::{GlobalStyleEdit, StyleField, StyleKind, style_fields};

#[cfg(all(windows, feature = "config-api"))]
pub use theme::{SYSTEM_COLORS, ThemeColorValue, ThemeEdit, color_keys};

#[cfg(all(windows, feature = "config-api"))]
pub use config::{
    Config, Error, Folder, Result, Schema, SchemaSelection, SwitcherDetails, ThemeSlot, Themes,
};

#[cfg(all(windows, feature = "config-api"))]
pub use deployer::profile::{UiLanguage, ui_language};

// Manual maintenance is a terminal adapter, not part of the UI-facing API.
#[cfg(all(windows, feature = "deploy-cli"))]
#[doc(hidden)]
pub mod maintenance_cli {
    pub use crate::deployer::maintenance::Maintenance;
    pub use crate::deployer::process::Exclusive;
    pub use crate::deployer::profile::{pipe_name, version};
}
