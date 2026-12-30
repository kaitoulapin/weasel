//! Narrow test-only raw request fixture for the native contention executable.
use super::{MessageClient, transport::native_error};
use crate::RequestHeader;
use std::time::Duration;

#[cxx::bridge(namespace = "weasel::ipc_test_data")]
mod ffi {
    struct Ack {
        value: u32,
        error: u32,
    }

    extern "Rust" {
        type MessageClient;
        fn new_message_client(name: &[u16]) -> Box<MessageClient>;
        fn connected(self: &MessageClient) -> bool;
        fn disconnect(self: &mut MessageClient);
        fn exchange(
            client: &mut MessageClient,
            command: u32,
            parameter: u32,
            session: u32,
            timeout_ms: u32,
        ) -> Ack;
    }
}

fn new_message_client(name: &[u16]) -> Box<MessageClient> {
    Box::new(MessageClient::new(name))
}

fn exchange(
    client: &mut MessageClient,
    command: u32,
    parameter: u32,
    session: u32,
    timeout_ms: u32,
) -> ffi::Ack {
    match client.transact(
        RequestHeader {
            command_id: command,
            parameter,
            session_id: session,
        },
        &[],
        Duration::from_millis(u64::from(timeout_ms)),
    ) {
        Ok(reply) => ffi::Ack {
            value: reply.0,
            error: 0,
        },
        Err(error) => ffi::Ack {
            value: 0,
            error: native_error(&error),
        },
    }
}
