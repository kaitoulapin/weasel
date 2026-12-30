//! Desktop integration: process initialization, Shell and notification area.
#[cfg(feature = "desktop")]
#[allow(unsafe_code, reason = "Win32 initialization and executable resources")]
mod runtime;
#[cfg(feature = "desktop")]
pub use runtime::*;
#[allow(unsafe_code, reason = "Win32 shell execution")]
pub mod shell;
#[cfg(feature = "desktop")]
#[allow(
    unsafe_code,
    reason = "Win32 tray notification and menu ownership boundary"
)]
pub mod tray;
