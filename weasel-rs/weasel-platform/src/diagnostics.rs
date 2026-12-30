//! ETW events and current rendering status.
#[cfg(feature = "tsf-diagnostics")]
#[allow(
    unsafe_code,
    reason = "ETW provider registration and string event boundary"
)]
pub mod ipc;
pub mod render;
