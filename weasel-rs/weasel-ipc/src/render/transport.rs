//! Tokio framing for a dedicated render connection. No GPU tasks on this runtime.
//! A timeout, malformed frame or cancelled write invalidates the connection;
//! never retry a partially written length-delimited message on the same pipe.
use super::wire::{Envelope, WireError, packet_len};
use std::{io, time::Duration};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

#[derive(Debug)]
pub enum TransportError {
    Io(io::Error),
    Timeout,
    Wire(WireError),
}

/// A single async owner per read/write half. Consume on any terminal error.
/// A cancelled read/write leaves the half poisoned so it cannot resume at
/// a potentially partial message boundary.
pub struct Reader<R> {
    io: R,
    poisoned: bool,
}
pub struct Writer<W> {
    io: W,
    poisoned: bool,
}
impl<R: AsyncRead + Unpin> Reader<R> {
    pub fn new(io: R) -> Self {
        Self {
            io,
            poisoned: false,
        }
    }
    pub async fn receive(&mut self, deadline: Duration) -> Result<Envelope, TransportError> {
        if self.poisoned {
            return Err(TransportError::Io(io::ErrorKind::BrokenPipe.into()));
        }
        self.poisoned = true;
        let result = tokio::time::timeout(deadline, async {
            let mut prefix = [0; 4];
            self.io
                .read_exact(&mut prefix)
                .await
                .map_err(TransportError::Io)?;
            let length = packet_len(prefix).map_err(TransportError::Wire)?;
            let mut bytes = Vec::with_capacity(4 + length);
            bytes.extend_from_slice(&prefix);
            bytes.resize(4 + length, 0);
            self.io
                .read_exact(&mut bytes[4..])
                .await
                .map_err(TransportError::Io)?;
            Envelope::decode_packet(&bytes).map_err(TransportError::Wire)
        })
        .await
        .map_err(|_| TransportError::Timeout)?;
        if result.is_ok() {
            self.poisoned = false;
        }
        result
    }
}
impl<W: AsyncWrite + Unpin> Writer<W> {
    pub fn new(io: W) -> Self {
        Self {
            io,
            poisoned: false,
        }
    }
    pub async fn send(
        &mut self,
        envelope: &Envelope,
        deadline: Duration,
    ) -> Result<(), TransportError> {
        if self.poisoned {
            return Err(TransportError::Io(io::ErrorKind::BrokenPipe.into()));
        }
        let bytes = envelope.encode_packet().map_err(TransportError::Wire)?;
        self.poisoned = true;
        let result = tokio::time::timeout(deadline, self.io.write_all(&bytes))
            .await
            .map_err(|_| TransportError::Timeout)?
            .map_err(TransportError::Io);
        if result.is_ok() {
            self.poisoned = false;
        }
        result
    }
}
