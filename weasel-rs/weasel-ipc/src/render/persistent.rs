//! Revision validation for the single persistent composition surface. Buffer
//! reuse belongs to the OS swap chain, never the IPC protocol.
use super::{slots::StateError, wire::*};

pub struct PersistentStream {
    offer: SurfaceOffer,
    stream: StreamId,
    last: Option<FrameId>,
    submitted: Option<FrameId>,
}
impl PersistentStream {
    pub fn new(offer: SurfaceOffer) -> Result<Self, StateError> {
        if !offer.valid() || offer.kind != TransportKind::PersistentSurface as i32 {
            return Err(StateError::InvalidMessage);
        }
        Ok(Self {
            stream: offer.stream.expect("validated offer"),
            offer,
            last: None,
            submitted: None,
        })
    }
    pub fn started(&self) -> bool {
        self.last.is_some()
    }
    pub fn request(&mut self, snapshot: &RenderSnapshot) -> Result<FrameId, StateError> {
        if !snapshot.valid() {
            return Err(StateError::InvalidMessage);
        }
        let id = snapshot.id.expect("validated snapshot");
        if id.stream != Some(self.stream) {
            return Err(StateError::WrongStream);
        }
        if self.last.is_some_and(|old| {
            old.revision >= id.revision || old.input_revision > id.input_revision
        }) {
            return Err(StateError::StaleRevision);
        }
        if self.last != self.submitted {
            return Err(StateError::WrongSlotState);
        }
        self.last = Some(id);
        Ok(id)
    }
    pub fn complete(&mut self, frame: &FrameReady) -> Result<(), StateError> {
        if !self.offer.supports_frame(frame) {
            return Err(StateError::InvalidMessage);
        }
        let id = frame
            .lease
            .and_then(|l| l.id)
            .ok_or(StateError::InvalidMessage)?;
        if self.last != Some(id) || self.submitted == Some(id) {
            return Err(StateError::WrongSlotState);
        }
        self.submitted = Some(id);
        Ok(())
    }
    /// True only when acknowledgement is for the newest submitted frame.
    /// Older reports are harmless but must not advertise a new renderer result.
    pub fn presented(&self, id: FrameId) -> Result<bool, StateError> {
        if !id.valid() {
            return Err(StateError::InvalidMessage);
        }
        if id.stream != Some(self.stream) {
            return Err(StateError::WrongStream);
        }
        if self.submitted == Some(id) {
            return Ok(true);
        }
        if self.submitted.is_some_and(|old| {
            id.revision < old.revision && id.input_revision <= old.input_revision
        }) {
            return Ok(false);
        }
        Err(StateError::StaleRevision)
    }
    pub fn heartbeat(&self, stream: StreamId) -> bool {
        self.started() && stream == self.stream
    }
}
