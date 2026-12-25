//! Windows platform-side remote candidate rendering adapters. Protocol types
//! and transport framing remain in weasel-ipc.
#[cfg(feature = "independent-presenter")]
pub(super) mod client;
#[cfg(feature = "remote-transport")]
pub(super) mod identity;
#[cfg(feature = "remote-transport")]
pub(super) mod model;
#[cfg(all(test, feature = "vello-base"))]
mod tests;
