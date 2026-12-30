//! Session lifecycle and retry policy, kept separate from the native transport.
#![forbid(unsafe_code)]
use super::{MessageClient, transport::native_error};
use crate::{Command, RequestHeader};
use std::num::NonZeroU32;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{ERROR_PIPE_NOT_CONNECTED, ERROR_SUCCESS};

const REQUEST_TIMEOUT: Duration = Duration::from_millis(500);
const START_TIMEOUT: Duration = Duration::from_secs(3);
const INITIAL_BACKOFF: Duration = Duration::from_millis(250);
const MAX_BACKOFF: Duration = Duration::from_secs(1);

pub struct SessionClient {
    transport: MessageClient,
    session: Option<NonZeroU32>,
    retired: Option<NonZeroU32>,
    needs_reset: bool,
    last_error: u32,
    retry_after: Option<Instant>,
    retry_delay: Duration,
    client_info: Vec<u16>,
}

impl SessionClient {
    pub fn new(name: &[u16], app: &[u16]) -> Self {
        let client_info = "action=session\nsession.client_app="
            .encode_utf16()
            .chain(app.iter().copied())
            .chain("\nsession.client_type=tsf\n.\n".encode_utf16())
            .collect();
        Self {
            transport: MessageClient::new(name),
            session: None,
            retired: None,
            needs_reset: false,
            last_error: ERROR_SUCCESS,
            retry_after: None,
            retry_delay: INITIAL_BACKOFF,
            client_info,
        }
    }

    fn backing_off(&self) -> bool {
        self.retry_after.is_some_and(|end| Instant::now() < end)
    }
    fn backoff(&mut self) {
        self.retry_after = Instant::now().checked_add(self.retry_delay);
        self.retry_delay = (self.retry_delay * 2).min(MAX_BACKOFF);
    }
    fn recovered(&mut self) {
        self.retry_after = None;
        self.retry_delay = INITIAL_BACKOFF;
    }
    fn retire(&mut self) {
        if let Some(id) = self.session.take() {
            self.retired = Some(id);
        }
        self.needs_reset = false;
    }
    fn id(&self) -> u32 {
        self.session.map_or(0, NonZeroU32::get)
    }

    pub fn connect(&mut self) -> bool {
        if self.backing_off() {
            return false;
        }
        if self.transport.connect(REQUEST_TIMEOUT).is_err() {
            self.last_error = ERROR_PIPE_NOT_CONNECTED;
            self.backoff();
            return false;
        }
        true
    }

    pub fn disconnect(&mut self) {
        if self.has_session() {
            self.end_session();
        }
        self.session = None;
        self.retired = None;
        self.needs_reset = false;
        self.transport.disconnect();
        self.recovered();
    }

    pub fn has_session(&self) -> bool {
        self.transport.connected() && self.session.is_some()
    }
    pub fn last_transport_error(&self) -> u32 {
        self.last_error
    }
    pub fn response(&self) -> &[u16] {
        self.transport.response()
    }
    pub fn abandon_input(&mut self) {
        if self.session.is_some() {
            self.needs_reset = true;
        }
    }

    fn send(&mut self, command: Command, parameter: u32, session: u32) -> Option<u32> {
        if self.backing_off() {
            return None;
        }
        let (timeout, payload) = if command == Command::StartSession {
            (START_TIMEOUT, self.client_info.as_slice())
        } else {
            (REQUEST_TIMEOUT, &[][..])
        };
        match self.transport.transact(
            RequestHeader::new(command, parameter, session),
            payload,
            timeout,
        ) {
            Ok(header) => {
                self.last_error = ERROR_SUCCESS;
                Some(header.0)
            }
            Err(error) => {
                self.last_error = native_error(&error);
                if !matches!(
                    command,
                    Command::Echo
                        | Command::UpdateInputPosition
                        | Command::FocusIn
                        | Command::FocusOut
                        | Command::ClearComposition
                        | Command::EndSession
                ) {
                    self.retire();
                }
                self.transport.disconnect();
                self.backoff();
                None
            }
        }
    }

    pub fn start_session(&mut self) {
        if self.backing_off() || !self.transport.connected() {
            return;
        }
        if self.session.is_some() && (self.echo() || self.session.is_some() || self.backing_off()) {
            return;
        }
        if let Some(id) = self.retired {
            if self.send(Command::EndSession, 0, id.get()).is_none() {
                return;
            }
            self.retired = None;
        }
        let reply = self.send(Command::StartSession, 0, 0);
        self.session = reply.and_then(NonZeroU32::new);
        if self.session.is_some() {
            self.needs_reset = false;
            self.recovered();
        } else if reply.is_some() {
            self.backoff();
        }
    }

    pub fn end_session(&mut self) {
        self.send(Command::EndSession, 0, self.id());
        self.session = None;
        self.needs_reset = false;
    }

    pub fn echo(&mut self) -> bool {
        if !self.has_session() {
            return false;
        }
        let expected = self.id();
        let Some(reply) = self.send(Command::Echo, 0, expected) else {
            return false;
        };
        if reply != expected {
            self.session = None;
            self.needs_reset = false;
            return false;
        }
        if self.needs_reset {
            if self.send(Command::ClearComposition, 0, expected).is_none() {
                return false;
            }
            self.needs_reset = false;
        }
        self.recovered();
        true
    }

    pub fn process_key(&mut self, key: u32) -> bool {
        if !self.has_session() {
            return false;
        }
        let reply = self
            .send(Command::ProcessKeyEvent, key, self.id())
            .unwrap_or(0);
        if reply == 0 && self.session.is_some() && self.response().is_empty() {
            self.retire();
            self.transport.disconnect();
            self.backoff();
        }
        reply != 0
    }

    fn active_command(&mut self, command: Command, parameter: u32) -> bool {
        self.has_session() && self.send(command, parameter, self.id()).unwrap_or(0) != 0
    }

    pub fn commit_composition(&mut self) -> bool {
        self.active_command(Command::CommitComposition, 0)
    }
    pub fn clear_composition(&mut self) -> bool {
        self.active_command(Command::ClearComposition, 0)
    }
    pub fn select_candidate(&mut self, index: u32) -> bool {
        self.active_command(Command::SelectCandidate, index)
    }
    pub fn highlight_candidate(&mut self, index: u32) -> bool {
        self.active_command(Command::HighlightCandidate, index)
    }
    pub fn change_page(&mut self, backward: bool) -> bool {
        self.active_command(Command::ChangePage, u32::from(backward))
    }
    pub fn update_position(&mut self, left: i32, top: i32, bottom: i32) {
        self.active_command(
            Command::UpdateInputPosition,
            pack_position(left, top, bottom),
        );
    }
    pub fn focus_in(&mut self) {
        self.active_command(Command::FocusIn, 0);
    }
    pub fn focus_out(&mut self) {
        self.active_command(Command::FocusOut, 0);
    }
    pub fn tray_command(&mut self, menu_id: u32) {
        self.send(Command::TrayCommand, menu_id, self.id());
    }
    pub fn shutdown_server(&mut self) {
        self.send(Command::ShutdownServer, 0, 0);
    }
    pub fn start_maintenance(&mut self) {
        self.send(Command::StartMaintenance, 0, 0);
        self.session = None;
    }
    pub fn end_maintenance(&mut self) {
        self.send(Command::EndMaintenance, 0, 0);
        self.session = None;
    }
}

impl Drop for SessionClient {
    fn drop(&mut self) {
        if self.transport.connected() {
            self.disconnect();
        }
    }
}

fn pack_position(left: i32, top: i32, bottom: i32) -> u32 {
    let height = i64::from(bottom) - i64::from(top);
    let shift =
        u32::from(height >= 128 || !(-2048..2048).contains(&left) || !(-2048..2048).contains(&top));
    let left = (left >> shift).clamp(-2048, 2047) as u32;
    let top = (top >> shift).clamp(-2048, 2047) as u32;
    let height = (height >> shift).clamp(0, 127) as u32;
    (shift << 31) | (height << 24) | ((top & 0xfff) << 12) | (left & 0xfff)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn packed_position_preserves_signed_coordinates_and_saturates_extremes() {
        assert_eq!(pack_position(0, 0, 1), 0x01000000);
        assert_eq!(pack_position(-2, -4, 0), 0x04ffcffe);
        assert_eq!(pack_position(2048, 0, 128), 0xc0000400);
        assert_eq!(pack_position(i32::MAX, i32::MIN, i32::MAX), 0xff8007ff);
    }
}
