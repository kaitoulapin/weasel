//! Header-only control requests use the same message transport as TSF.
#![forbid(unsafe_code)]
use super::MessageClient;
use crate::{ReplyHeader, RequestHeader};
use std::{io, time::Duration};

/// Synchronous message-mode connection for header-only control requests.
/// A disconnected write can reconnect once; a lost reply is never replayed.
/// The deadline covers connect/reconnect, write and reply; cancellation drains native I/O.
pub struct HeaderClient {
    pub(super) transport: MessageClient,
    pub(super) timeout: Duration,
}

impl HeaderClient {
    pub fn connect(name: &[u16]) -> io::Result<Self> {
        Self::connect_with_timeout(name, Duration::from_secs(30))
    }

    pub fn connect_with_timeout(name: &[u16], timeout: Duration) -> io::Result<Self> {
        let mut transport = MessageClient::new(name);
        transport.connect(timeout)?;
        Ok(Self { transport, timeout })
    }

    /// Sends a fixed-size request and expects exactly one reply DWORD.
    pub fn send(&mut self, request: RequestHeader) -> io::Result<ReplyHeader> {
        self.transport.transact_header(request, self.timeout)
    }
}
