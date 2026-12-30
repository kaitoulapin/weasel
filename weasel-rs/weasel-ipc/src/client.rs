//! Synchronous named-pipe clients and session management.
mod header;
mod session;
mod transport;

pub use crate::win32::client::{current_user_pipe_name, current_username};
pub use header::HeaderClient;
pub use session::SessionClient;
pub use transport::MessageClient;
#[cfg(feature = "test-transport")]
pub(crate) use transport::native_error;

#[cfg(test)]
mod tests;
