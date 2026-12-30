//! Windows appearance projections and their independent subscriptions.
#[cfg(feature = "settings-appearance")]
mod settings;
#[cfg(feature = "settings-appearance")]
pub use settings::*;
#[cfg(feature = "system-theme")]
pub mod theme;
