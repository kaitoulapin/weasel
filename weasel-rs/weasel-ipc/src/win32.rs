//! Private Windows system boundary. Native calls and raw storage remain here;
//! protocol, client sessions, workers, and activation policy consume safe APIs.
#[cfg(feature = "ui-activation")]
pub(crate) mod activation;
#[cfg(feature = "native-client")]
pub(crate) mod client;
pub(crate) mod overlapped;
#[cfg(any(feature = "native-client", feature = "ui-activation"))]
mod pipe;
#[cfg(feature = "native-server")]
pub(crate) mod security;
#[cfg(feature = "native-server")]
pub(crate) mod server;
#[cfg(all(test, feature = "native-client"))]
pub(crate) mod test_pipe;
