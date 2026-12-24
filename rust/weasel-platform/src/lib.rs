//! Safe Windows platform and imported native-library adapters.
#![cfg(windows)]

#[allow(unsafe_code, reason = "Win32 console events and control handler")]
pub mod console;
#[cfg(feature = "preview")]
pub mod preview;
#[allow(unsafe_code, reason = "Win32 COM and synchronization ownership")]
pub mod process;
#[allow(unsafe_code, reason = "Win32 registry value access")]
pub mod registry;
#[cfg(feature = "setup")]
pub mod setup;
#[allow(unsafe_code, reason = "Win32 shell execution")]
pub mod shell;
#[allow(unsafe_code, reason = "Win32 system queries")]
pub mod system;
#[allow(unsafe_code, reason = "Win32 wait with synchronous message dispatch")]
pub mod window;
