//! The Weasel named-pipe protocol and optional Windows transports.
//! Independent of the input engine and Windows UI.

#[forbid(unsafe_code)]
mod frame;

#[cfg(all(
    windows,
    any(
        feature = "native-server",
        feature = "native-client",
        feature = "ui-activation"
    )
))]
#[allow(
    unsafe_code,
    reason = "shared Win32 overlapped I/O ownership and cancellation"
)]
mod overlapped;

#[cfg(all(windows, feature = "ui-activation"))]
#[allow(unsafe_code, reason = "Win32 session-local activation pipe transport")]
pub mod activation;
#[cfg(all(windows, feature = "native-client"))]
#[allow(
    unsafe_code,
    reason = "Win32 named-pipe client and owned handle adapter"
)]
pub mod client;
#[cfg(all(
    windows,
    any(feature = "native-server", feature = "native-client-bridge")
))]
#[allow(
    unsafe_code,
    reason = "native ABI boundary; keep foreign pointer access here"
)]
mod ffi;
#[cfg(all(windows, feature = "native-server"))]
#[allow(
    unsafe_code,
    reason = "Win32 overlapped pipe transport and security descriptor adapter"
)]
pub mod server;
pub use frame::{
    Command, FrameError, MAX_BODY_BYTES, MAX_FRAME_BYTES, REPLY_HEADER_BYTES, REQUEST_HEADER_BYTES,
    ReplyFrame, ReplyHeader, RequestFrame, RequestHeader, Utf16Body,
};

/// The existing per-user pipe name, without a trailing NUL. Keep UTF-16
/// code units intact even when the Windows account name is not valid Unicode.
pub fn pipe_name_for_user(username: &[u16]) -> Vec<u16> {
    r"\\.\pipe\"
        .encode_utf16()
        .chain(username.iter().copied())
        .chain(r"\WeaselNamedPipe".encode_utf16())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_pipe_name_and_raw_username() {
        let username = [0x5019, 0xd800];
        let expected = r"\\.\pipe\"
            .encode_utf16()
            .chain(username)
            .chain(r"\WeaselNamedPipe".encode_utf16())
            .collect::<Vec<_>>();
        assert_eq!(pipe_name_for_user(&username), expected);
    }
}

#[cfg(feature = "render-protocol")]
#[forbid(unsafe_code)]
pub mod render;
