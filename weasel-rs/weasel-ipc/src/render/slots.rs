//! Single-stream lifecycle state independent of the transport and compositor.
//! A FrameApplied acknowledgement is deliberately not permission to reuse
//! the detached slot. Reuse requires a separate, exact retirement proof.
use super::wire::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    Free,
    Rendering(FrameId),
    Ready(FrameId),
    Displayed(FrameId),
    Retiring(FrameId),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateError {
    WrongStream,
    StaleRevision,
    WrongSlotState,
    InvalidMessage,
}
pub struct RendererPool {
    stream: StreamId,
    offer: SurfaceOffer,
    last: Option<FrameId>,
    pending: Option<RenderSnapshot>,
    hidden: bool,
    slots: [Slot; SLOT_COUNT],
}
impl RendererPool {
    pub fn new(offer: SurfaceOffer) -> Result<Self, StateError> {
        if !offer.valid() || offer.kind == TransportKind::PersistentSurface as i32 {
            return Err(StateError::InvalidMessage);
        }
        Ok(Self {
            stream: offer.stream.expect("validated offer"),
            offer,
            last: None,
            pending: None,
            hidden: true,
            slots: [Slot::Free; SLOT_COUNT],
        })
    }
    fn accept(&mut self, id: FrameId) -> Result<(), StateError> {
        if !id.valid() {
            return Err(StateError::InvalidMessage);
        }
        if id.stream != Some(self.stream) {
            return Err(StateError::WrongStream);
        }
        if self.last.is_some_and(|last| {
            last.revision >= id.revision || last.input_revision > id.input_revision
        }) {
            return Err(StateError::StaleRevision);
        }
        self.last = Some(id);
        Ok(())
    }
    /// Only the newest not-yet-started snapshot is retained.
    pub fn submit(&mut self, snapshot: RenderSnapshot) -> Result<(), StateError> {
        if !snapshot.valid() {
            return Err(StateError::InvalidMessage);
        }
        self.accept(snapshot.id.ok_or(StateError::InvalidMessage)?)?;
        self.pending = Some(snapshot);
        self.hidden = false;
        Ok(())
    }
    /// No waiting on the input path when both slots are busy.
    pub fn take_next(&mut self) -> Option<(Lease, RenderSnapshot)> {
        let slot = self.slots.iter().position(|s| *s == Slot::Free)?;
        let snapshot = self.pending.take()?;
        let id = snapshot.id.expect("validated snapshot");
        self.slots[slot] = Slot::Rendering(id);
        Some((
            Lease {
                id: Some(id),
                slot: slot as u32,
            },
            snapshot,
        ))
    }
    fn locate(&self, lease: Lease) -> Result<(usize, FrameId), StateError> {
        if !lease.valid() {
            return Err(StateError::InvalidMessage);
        }
        let id = lease.id.ok_or(StateError::InvalidMessage)?;
        if id.stream != Some(self.stream) {
            return Err(StateError::WrongStream);
        }
        Ok((lease.slot as usize, id))
    }
    /// Called after the producer knows rendering/presentation work is safe to publish.
    /// If newer content arrived, discard this unpublished frame without IPC.
    pub fn complete(&mut self, frame: &FrameReady) -> Result<bool, StateError> {
        if !self.offer.supports_frame(frame) {
            return Err(StateError::InvalidMessage);
        }
        let (slot, id) = self.locate(frame.lease.ok_or(StateError::InvalidMessage)?)?;
        if self.slots[slot] != Slot::Rendering(id) {
            return Err(StateError::WrongSlotState);
        }
        let publish = !self.hidden && self.last == Some(id);
        self.slots[slot] = if publish { Slot::Ready(id) } else { Slot::Free };
        Ok(publish)
    }
    /// Only call after failed rendering work has been safely drained.
    pub fn fail(&mut self, lease: Lease) -> Result<(), StateError> {
        let (slot, id) = self.locate(lease)?;
        if self.slots[slot] != Slot::Rendering(id) {
            return Err(StateError::WrongSlotState);
        }
        self.slots[slot] = Slot::Free;
        Ok(())
    }
    pub fn applied(&mut self, lease: Lease) -> Result<(), StateError> {
        let (slot, id) = self.locate(lease)?;
        if self.slots[slot] != Slot::Ready(id) {
            return Err(StateError::WrongSlotState);
        }
        // The presenter committed the visual switch. Never reuse the old
        // displayed slot until a distinct compositor-safe release arrives.
        for s in &mut self.slots {
            if let Slot::Displayed(old) = *s {
                *s = Slot::Retiring(old);
            }
        }
        // A hide processed first must not resurrect a logical visible frame.
        self.slots[slot] = if self.hidden {
            Slot::Retiring(id)
        } else {
            Slot::Displayed(id)
        };
        Ok(())
    }
    pub fn release(&mut self, release: FrameRelease) -> Result<(), StateError> {
        let lease = release.lease.ok_or(StateError::InvalidMessage)?;
        let (slot, id) = self.locate(lease)?;
        let expected = match ReleaseKind::try_from(release.kind) {
            Ok(ReleaseKind::Discarded) => Slot::Ready(id),
            Ok(ReleaseKind::Retired) => Slot::Retiring(id),
            _ => return Err(StateError::InvalidMessage),
        };
        if self.slots[slot] != expected {
            return Err(StateError::WrongSlotState);
        }
        self.slots[slot] = Slot::Free;
        Ok(())
    }
    pub fn hide(&mut self, id: FrameId) -> Result<(), StateError> {
        self.accept(id)?;
        self.hidden = true;
        self.pending = None;
        for s in &mut self.slots {
            if let Slot::Displayed(old) = *s {
                *s = Slot::Retiring(old);
            }
        }
        Ok(())
    }
    // Disconnect destroys this pool and its resource owners; never reinitialize
    // the same generation with live resource handles.
}

/// Presenter-side state: changes to hit geometry and visual selection are
/// serialized on the window-owning thread. The caller must apply the visual
/// successfully before acknowledging the frame.
pub struct PresenterState {
    stream: StreamId,
    offer: SurfaceOffer,
    last: Option<FrameId>,
    desired: Option<FrameId>,
    shown: Option<FrameReady>,
    retiring: [Option<Lease>; SLOT_COUNT],
}
impl PresenterState {
    pub fn new(offer: SurfaceOffer) -> Result<Self, StateError> {
        if !offer.valid() || offer.kind == TransportKind::PersistentSurface as i32 {
            return Err(StateError::InvalidMessage);
        }
        Ok(Self {
            stream: offer.stream.expect("validated offer"),
            offer,
            last: None,
            desired: None,
            shown: None,
            retiring: [None; SLOT_COUNT],
        })
    }
    fn accept(&mut self, id: FrameId) -> Result<(), StateError> {
        if !id.valid() {
            return Err(StateError::InvalidMessage);
        }
        if id.stream != Some(self.stream) {
            return Err(StateError::WrongStream);
        }
        if self.last.is_some_and(|last| {
            id.revision <= last.revision || id.input_revision < last.input_revision
        }) {
            return Err(StateError::StaleRevision);
        }
        self.last = Some(id);
        Ok(())
    }
    pub fn request(&mut self, id: FrameId) -> Result<(), StateError> {
        self.accept(id)?;
        self.desired = Some(id);
        Ok(())
    }
    fn checked_lease(&self, frame: &FrameReady) -> Result<Lease, StateError> {
        if !self.offer.supports_frame(frame) {
            return Err(StateError::InvalidMessage);
        }
        let lease = frame.lease.ok_or(StateError::InvalidMessage)?;
        if lease.id.and_then(|id| id.stream) != Some(self.stream) {
            return Err(StateError::WrongStream);
        }
        let slot = lease.slot as usize;
        if self.retiring[slot].is_some()
            || self
                .shown
                .as_ref()
                .and_then(|f| f.lease)
                .is_some_and(|shown| shown.slot == lease.slot)
        {
            return Err(StateError::WrongSlotState);
        }
        Ok(lease)
    }
    pub fn can_apply(&self, frame: &FrameReady) -> Result<bool, StateError> {
        let lease = self.checked_lease(frame)?;
        Ok(self.desired == lease.id)
    }
    fn retire_shown(&mut self) -> Option<Lease> {
        let old = self.shown.take()?.lease.expect("validated frame");
        self.retiring[old.slot as usize] = Some(old);
        Some(old)
    }
    /// Call only after successful visual commit, on the same owner thread,
    /// without processing another snapshot between can_apply and applied.
    pub fn applied(&mut self, frame: FrameReady) -> Result<Lease, StateError> {
        let lease = self.checked_lease(&frame)?;
        if self.desired != lease.id {
            return Err(StateError::StaleRevision);
        }
        self.retire_shown();
        self.shown = Some(frame);
        Ok(lease)
    }
    pub fn discard(&self, frame: &FrameReady) -> Result<FrameRelease, StateError> {
        let lease = self.checked_lease(frame)?;
        Ok(FrameRelease {
            lease: Some(lease),
            kind: ReleaseKind::Discarded as i32,
        })
    }
    /// Call after hiding/detaching the visual; retire rather than freeing.
    pub fn hide(&mut self, id: FrameId) -> Result<Option<Lease>, StateError> {
        self.accept(id)?;
        self.desired = None;
        Ok(self.retire_shown())
    }
    /// Only the native presentation owner can assert compositor retirement.
    pub fn retired(&mut self, lease: Lease) -> Result<FrameRelease, StateError> {
        if !lease.valid() {
            return Err(StateError::InvalidMessage);
        }
        let slot = lease.slot as usize;
        if self.retiring[slot] != Some(lease) {
            return Err(StateError::WrongSlotState);
        }
        self.retiring[slot] = None;
        Ok(FrameRelease {
            lease: Some(lease),
            kind: ReleaseKind::Retired as i32,
        })
    }
    pub fn retiring(&self) -> impl Iterator<Item = Lease> + '_ {
        self.retiring.iter().flatten().copied()
    }
    /// Reject pointer actions on an old frame when the input model or window
    /// revision changed. Callers also validate against the live TSF session.
    pub fn interactive_frame(&self) -> Option<&FrameReady> {
        self.shown
            .as_ref()
            .filter(|frame| frame.lease.and_then(|l| l.id) == self.desired)
    }
}
