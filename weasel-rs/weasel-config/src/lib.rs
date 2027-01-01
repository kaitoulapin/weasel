#![cfg_attr(not(test), forbid(unsafe_code))]

#[cfg(feature = "frontend-deploy")]
pub mod frontend_deploy;

#[cfg(feature = "frontend-deploy")]
pub mod frontend_snapshot;

#[cfg(all(windows, feature = "config-api"))]
mod deployer;

#[cfg(all(windows, feature = "config-api"))]
mod config;

#[cfg(all(windows, feature = "config-api"))]
pub mod language_profile;

#[cfg(all(windows, feature = "config-api"))]
pub mod preferences;

#[cfg(all(windows, feature = "config-api"))]
mod behavior;
#[cfg(all(windows, feature = "config-api"))]
mod experimental;
#[cfg(all(windows, feature = "config-api"))]
mod style;
#[cfg(all(windows, feature = "config-api"))]
pub use behavior::{BehaviorOption, InputBehavior};
#[cfg(all(windows, feature = "config-api"))]
pub use experimental::RenderPreferences;
#[cfg(all(windows, feature = "config-api"))]
pub use weasel_core::render_backend::{
    D2dDevicePreference, RenderBackend, RendererPriority, VelloGpuBackend,
};
#[cfg(all(windows, feature = "config-api"))]
mod preview;
#[cfg(all(windows, feature = "config-api"))]
mod theme;
#[cfg(all(windows, feature = "config-api"))]
pub use preview::{PreviewScope, PreviewSnapshot, ResolvedPreview};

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
    pub use crate::deployer::profile::version;
    pub use weasel_ipc::client::current_user_pipe_name as pipe_name;
}

#[cfg(all(windows, feature = "config-api"))]
pub use weasel_platform::render_diagnostics::{DrawingDevice, RenderStatus, RenderStatusKind};
