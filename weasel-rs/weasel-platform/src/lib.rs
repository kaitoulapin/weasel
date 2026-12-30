//! Safe Windows platform and imported native-library adapters.
#![cfg(windows)]

#[allow(unsafe_code, reason = "Win32 console events and control handler")]
pub mod console;
pub mod desktop;
#[cfg(feature = "desktop-picker")]
pub use window::picker as desktop_picker;
pub mod diagnostics;
#[cfg(feature = "graphics-base")]
#[allow(
    unsafe_code,
    reason = "DirectX COM resource ownership and generated CXX boundary"
)]
pub mod graphics;
#[cfg(feature = "tsf-diagnostics")]
pub use diagnostics::ipc as ipc_diagnostics;
#[cfg(any(feature = "logging", feature = "independent-presenter"))]
pub mod logging;
#[cfg(all(feature = "graphics", any(not(test), feature = "preview")))]
pub use window::notice;
#[cfg(feature = "preview")]
pub use window::preview;
#[allow(unsafe_code, reason = "Win32 COM and synchronization ownership")]
pub mod process;
pub mod registry;
pub use diagnostics::render as render_diagnostics;
#[cfg(feature = "setup")]
pub mod setup;
pub use desktop::shell;
#[allow(unsafe_code, reason = "Win32 system queries")]
pub mod system;
#[cfg(feature = "desktop")]
pub use desktop::tray;
#[cfg(feature = "updates")]
#[allow(unsafe_code, reason = "WinSparkle SDK lifetime boundary")]
pub mod updates;
#[allow(unsafe_code, reason = "Win32 wait with synchronous message dispatch")]
pub mod window;

// The host imports the native PanelDispatch implementation; its integration
// tests run via Xmake test-render, which links the generated CXX bridge.
#[cfg(all(
    feature = "graphics",
    any(not(test), feature = "preview", feature = "independent-renderer")
))]
pub use window::panel;

// The CXX metrics adapter is linked in the native integration test target.
#[cfg(all(feature = "native-bridge", not(test)))]
#[allow(unsafe_code, reason = "generated CXX measurement adapter boundary")]
mod render_bridge;

// The native TSF static archive exports the typed IPC client even without rendering IPC.
#[cfg(feature = "native-bridge")]
use weasel_ipc as _;
