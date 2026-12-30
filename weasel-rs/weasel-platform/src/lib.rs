//! Safe Windows platform and imported native-library adapters.
#![cfg(windows)]

#[allow(unsafe_code, reason = "Win32 console events and control handler")]
pub mod console;
#[cfg(feature = "desktop")]
#[allow(unsafe_code, reason = "Win32 initialization and executable resources")]
pub mod desktop;
#[cfg(feature = "desktop-picker")]
#[allow(unsafe_code, reason = "Win32 GDI snapshot and picker message handling")]
pub mod desktop_picker;
#[cfg(feature = "graphics-base")]
#[allow(
    unsafe_code,
    reason = "DirectX COM resource ownership and generated CXX boundary"
)]
pub mod graphics;
#[cfg(feature = "tsf-diagnostics")]
#[allow(
    unsafe_code,
    reason = "ETW provider registration and string event boundary"
)]
pub mod ipc_diagnostics;
#[cfg(any(feature = "logging", feature = "independent-presenter"))]
pub mod logging;
#[cfg(all(feature = "graphics", any(not(test), feature = "preview")))]
pub mod notice;
#[cfg(feature = "preview")]
#[allow(unsafe_code, reason = "Win32 preview window and graphics ownership")]
pub mod preview;
#[allow(unsafe_code, reason = "Win32 COM and synchronization ownership")]
pub mod process;
pub mod registry;
pub mod render_diagnostics;
#[cfg(feature = "setup")]
pub mod setup;
#[allow(unsafe_code, reason = "Win32 shell execution")]
pub mod shell;
#[allow(unsafe_code, reason = "Win32 system queries")]
pub mod system;
#[cfg(feature = "desktop")]
#[allow(
    unsafe_code,
    reason = "Win32 tray notification and menu ownership boundary"
)]
pub mod tray;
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
#[allow(
    unsafe_code,
    reason = "Win32 candidate window ownership and CXX callback boundary"
)]
pub mod panel;

// The CXX metrics adapter is linked in the native integration test target.
#[cfg(all(feature = "native-bridge", not(test)))]
#[allow(unsafe_code, reason = "generated CXX measurement adapter boundary")]
mod render_bridge;

// The native TSF static archive exports the typed IPC client even without rendering IPC.
#[cfg(feature = "native-bridge")]
use weasel_ipc as _;
