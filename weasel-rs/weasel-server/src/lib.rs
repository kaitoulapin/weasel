//! Server request coordination, separate from Windows presentation and the
//! message-mode transport.

pub mod dispatch;
#[cfg(all(windows, any(feature = "native-engine", feature = "test-transport")))]
#[allow(
    unsafe_code,
    reason = "native ABI boundary; keep foreign pointer access here"
)]
mod ffi;
#[cfg(all(windows, feature = "native-host"))]
mod runtime;
#[cfg(all(windows, feature = "native-host"))]
mod service_window;
pub mod startup;

#[cfg(all(
    windows,
    any(feature = "desktop-host", all(test, feature = "native-host"))
))]
mod desktop;
#[cfg(all(windows, feature = "desktop-host"))]
pub use desktop::bridge::run_command_tail;

// Preserve the legacy archive fixture for C++ compatibility tests only.
#[cfg(all(windows, feature = "native-engine"))]
use weasel_engine as _;
