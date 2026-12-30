//! Outbound C and CXX ABI entry points for the Windows IPC crate.
//! Native operating-system calls remain encapsulated by their transport owners.

#[cfg(feature = "native-client-bridge")]
mod client;
#[cfg(feature = "native-server")]
mod server;
#[cfg(feature = "test-transport")]
mod test_client;
#[cfg(feature = "test-transport")]
mod test_transport;
