use std::fmt;

/// The native protocol uses three DWORDs for a request and one for a reply.
pub const REQUEST_HEADER_BYTES: usize = 12;
pub const REPLY_HEADER_BYTES: usize = 4;
/// Native PipeChannel reserves this many bytes for the whole outgoing frame.
pub const MAX_FRAME_BYTES: usize = 64 * 1024;
/// The legacy reader accepts a header followed by up to one full buffer.
pub const MAX_BODY_BYTES: usize = MAX_FRAME_BYTES;

/// Stable native IPC protocol values, not the engine's internal command IDs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Command {
    Echo = 0x8001,
    StartSession = 0x8002,
    EndSession = 0x8003,
    ProcessKeyEvent = 0x8004,
    ShutdownServer = 0x8005,
    FocusIn = 0x8006,
    FocusOut = 0x8007,
    UpdateInputPosition = 0x8008,
    StartMaintenance = 0x8009,
    EndMaintenance = 0x800a,
    CommitComposition = 0x800b,
    ClearComposition = 0x800c,
    TrayCommand = 0x800d,
    SelectCandidate = 0x800e,
    HighlightCandidate = 0x800f,
    ChangePage = 0x8010,
    ReloadRenderPreferences = 0x8011,
    ReloadFrontendConfig = 0x8100,
}

impl Command {
    pub fn from_raw(value: u32) -> Option<Self> {
        Some(match value {
            0x8001 => Self::Echo,
            0x8002 => Self::StartSession,
            0x8003 => Self::EndSession,
            0x8004 => Self::ProcessKeyEvent,
            0x8005 => Self::ShutdownServer,
            0x8006 => Self::FocusIn,
            0x8007 => Self::FocusOut,
            0x8008 => Self::UpdateInputPosition,
            0x8009 => Self::StartMaintenance,
            0x800a => Self::EndMaintenance,
            0x800b => Self::CommitComposition,
            0x800c => Self::ClearComposition,
            0x800d => Self::TrayCommand,
            0x800e => Self::SelectCandidate,
            0x800f => Self::HighlightCandidate,
            0x8010 => Self::ChangePage,
            0x8011 => Self::ReloadRenderPreferences,
            0x8100 => Self::ReloadFrontendConfig,
            _ => return None,
        })
    }
}

/// The raw command word remains recoverable even for unknown commands. The
/// legacy server replies with zero to those instead of disconnecting the peer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RequestHeader {
    pub command_id: u32,
    pub parameter: u32,
    pub session_id: u32,
}

impl RequestHeader {
    pub const fn new(command: Command, parameter: u32, session_id: u32) -> Self {
        Self {
            command_id: command as u32,
            parameter,
            session_id,
        }
    }

    pub fn command(self) -> Option<Command> {
        Command::from_raw(self.command_id)
    }

    pub fn encode(self) -> [u8; REQUEST_HEADER_BYTES] {
        let mut bytes = [0; REQUEST_HEADER_BYTES];
        bytes[..4].copy_from_slice(&self.command_id.to_le_bytes());
        bytes[4..8].copy_from_slice(&self.parameter.to_le_bytes());
        bytes[8..].copy_from_slice(&self.session_id.to_le_bytes());
        bytes
    }

    pub fn decode(bytes: [u8; REQUEST_HEADER_BYTES]) -> Self {
        let [a, b, c, d, e, f, g, h, i, j, k, l] = bytes;
        Self {
            command_id: u32::from_le_bytes([a, b, c, d]),
            parameter: u32::from_le_bytes([e, f, g, h]),
            session_id: u32::from_le_bytes([i, j, k, l]),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReplyHeader(pub u32);

impl ReplyHeader {
    pub const fn encode(self) -> [u8; REPLY_HEADER_BYTES] {
        self.0.to_le_bytes()
    }

    pub const fn decode(bytes: [u8; REPLY_HEADER_BYTES]) -> Self {
        Self(u32::from_le_bytes(bytes))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameError {
    ShortHeader,
    BodyTooLarge,
    OddBodyLength,
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ShortHeader => "truncated IPC header",
            Self::BodyTooLarge => "IPC body exceeds the channel capacity",
            Self::OddBodyLength => "IPC UTF-16 body contains a partial code unit",
        })
    }
}

impl std::error::Error for FrameError {}

/// A bounded, borrowed UTF-16LE payload. No alignment assumption, implicit
/// terminator, lossy Unicode conversion, or allocation during decoding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Utf16Body<'a>(&'a [u8]);

impl<'a> Utf16Body<'a> {
    fn decode(bytes: &'a [u8]) -> Result<Self, FrameError> {
        if bytes.len() > MAX_BODY_BYTES {
            return Err(FrameError::BodyTooLarge);
        }
        if !bytes.len().is_multiple_of(2) {
            return Err(FrameError::OddBodyLength);
        }
        Ok(Self(bytes))
    }

    pub const fn as_bytes(self) -> &'a [u8] {
        self.0
    }

    pub fn units(self) -> impl ExactSizeIterator<Item = u16> + 'a {
        self.0
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(u16::from_le_bytes)
    }
}

/// Decode a complete message-mode request, independent of native struct layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RequestFrame<'a> {
    pub header: RequestHeader,
    pub body: Utf16Body<'a>,
}

impl<'a> RequestFrame<'a> {
    pub fn decode(bytes: &'a [u8]) -> Result<Self, FrameError> {
        let (header, body) = bytes.split_first_chunk().ok_or(FrameError::ShortHeader)?;
        Ok(Self {
            header: RequestHeader::decode(*header),
            body: Utf16Body::decode(body)?,
        })
    }

    /// Encode into reusable storage without a terminating NUL. Invalid
    /// lengths leave the previous output intact.
    pub fn encode_into(
        header: RequestHeader,
        body: &[u16],
        output: &mut Vec<u8>,
    ) -> Result<(), FrameError> {
        encode_into(&header.encode(), body, output)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReplyFrame<'a> {
    pub header: ReplyHeader,
    pub body: Utf16Body<'a>,
}

impl<'a> ReplyFrame<'a> {
    pub fn decode(bytes: &'a [u8]) -> Result<Self, FrameError> {
        let (header, body) = bytes.split_first_chunk().ok_or(FrameError::ShortHeader)?;
        Ok(Self {
            header: ReplyHeader::decode(*header),
            body: Utf16Body::decode(body)?,
        })
    }

    pub fn encode_into(
        header: ReplyHeader,
        body: &[u16],
        output: &mut Vec<u8>,
    ) -> Result<(), FrameError> {
        encode_into(&header.encode(), body, output)
    }
}

fn encode_into(header: &[u8], body: &[u16], output: &mut Vec<u8>) -> Result<(), FrameError> {
    if body.len() > (MAX_FRAME_BYTES - header.len()) / 2 {
        return Err(FrameError::BodyTooLarge);
    }
    output.clear();
    output.reserve(header.len() + body.len() * 2);
    output.extend_from_slice(header);
    append_utf16(body, output);
    Ok(())
}

pub(crate) fn append_utf16(body: &[u16], output: &mut Vec<u8>) {
    output.extend(body.iter().flat_map(|unit| unit.to_le_bytes()));
}

#[cfg(test)]
mod tests;
