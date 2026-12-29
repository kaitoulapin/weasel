#[cfg(feature = "desktop-host")]
pub(crate) mod bridge;
#[cfg(feature = "desktop-host")]
mod host;
mod menu;
mod tray;
mod update_channel;
mod update_feedback;
