//! Server request coordination, separate from Windows presentation and the
//! message-mode transport.

pub mod dispatch;
#[cfg(all(windows, feature = "native-host"))]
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

// Keep the native engine exports in the production server's single static
// archive. The isolated transport/dispatch tests do not require librime.
#[cfg(all(windows, feature = "native-engine"))]
use weasel_engine as _;
