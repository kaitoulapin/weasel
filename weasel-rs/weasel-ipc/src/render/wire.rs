//! Versioned protobuf messages. Generated from proto/render.proto;
//! validation and framing are handwritten, not the schema.
use prost::Message;

pub const VERSION: u32 = 1;
pub const MAX_PACKET: usize = 1024 * 1024;
pub const MAX_SURFACE_BYTES: u64 = 64 * 1024 * 1024;
pub const SLOT_COUNT: usize = 2;
const MAX_CANDIDATES: usize = 1024;

include!(concat!(env!("OUT_DIR"), "/rabbit.render.v1.rs"));
pub use envelope::Payload;

impl StreamId {
    pub fn valid(self) -> bool {
        self.session != 0
            && self.connection_epoch != 0
            && self.context_generation != 0
            && self.window_generation != 0
            && self.surface_generation != 0
    }
}

impl FrameId {
    pub fn valid(self) -> bool {
        self.stream.is_some_and(StreamId::valid) && self.revision > 0
    }
}

impl Rect {
    fn ordered(self) -> bool {
        self.left <= self.right && self.top <= self.bottom
    }
    fn clipped(self, width: u32, height: u32) -> bool {
        self.ordered()
            && self.left >= 0
            && self.top >= 0
            && i64::from(self.right) <= i64::from(width)
            && i64::from(self.bottom) <= i64::from(height)
    }
}

impl Text {
    fn valid(&self) -> bool {
        self.units.len().is_multiple_of(2) && self.attributes.len() <= self.units.len() + 1
    }
}

impl Content {
    fn valid(&self) -> bool {
        self.candidates.len() <= MAX_CANDIDATES
            && self.labels.len() <= MAX_CANDIDATES
            && self.comments.len() <= MAX_CANDIDATES
            && self
                .preedit
                .iter()
                .chain(&self.auxiliary)
                .chain(&self.candidates)
                .chain(&self.labels)
                .chain(&self.comments)
                .all(Text::valid)
    }
}

impl Status {
    fn valid(&self) -> bool {
        self.schema_id.len().is_multiple_of(2) && self.schema_name.len().is_multiple_of(2)
    }
}

impl StyleSnapshot {
    fn valid(&self) -> bool {
        [
            &self.font_face,
            &self.label_font_face,
            &self.comment_font_face,
            &self.label_text_format,
            &self.mark_text,
            &self.current_zhung_icon,
            &self.current_ascii_icon,
            &self.current_half_icon,
            &self.current_full_icon,
        ]
        .into_iter()
        .all(|v| v.len().is_multiple_of(2))
    }
}

impl RenderSnapshot {
    pub fn valid(&self) -> bool {
        self.id.is_some_and(FrameId::valid)
            && self.content.as_ref().is_some_and(Content::valid)
            && self.status.as_ref().is_some_and(Status::valid)
            && self.style.as_ref().is_some_and(StyleSnapshot::valid)
            && self.anchor.is_some_and(Rect::ordered)
            && self.work_area.is_some_and(Rect::ordered)
            && (24..=1920).contains(&self.dpi)
            && (!self.owner_presentation || (0.0..=1.0).contains(&self.bar_scale))
    }
}

impl SurfaceExtent {
    pub fn valid(self) -> bool {
        (1..=8192).contains(&self.width)
            && (1..=8192).contains(&self.height)
            && u64::from(self.width) * u64::from(self.height) * 4 <= MAX_SURFACE_BYTES
    }
    pub fn contains(self, width: u32, height: u32) -> bool {
        width > 0 && height > 0 && width <= self.width && height <= self.height
    }
}
impl SlotOffer {
    fn handle_valid(&self) -> bool {
        (self.recipient_handle != 0) != (self.source_handle != 0)
    }

    fn offered_handle(&self) -> u64 {
        self.recipient_handle | self.source_handle
    }
}

impl SurfaceOffer {
    /// True only for the negotiated pull protocol. Validate before use.
    pub fn uses_source_handles(&self) -> bool {
        self.slots
            .first()
            .is_some_and(|slot| slot.source_handle != 0)
    }

    pub fn valid(&self) -> bool {
        if self.kind == TransportKind::PersistentSurface as i32 {
            return self.stream.is_some_and(StreamId::valid)
                && self.extent.is_some_and(SurfaceExtent::valid)
                && self.slots.len() == 1
                && self.slots[0].slot == 0
                && self.slots[0].handle_valid()
                && self.slots[0].byte_capacity == 0;
        }
        self.stream.is_some_and(StreamId::valid)
            && self.extent.is_none()
            && self.slots.len() == SLOT_COUNT
            && self.slots[0].slot == 0
            && self.slots[1].slot == 1
            && self.slots[0].offered_handle() != self.slots[1].offered_handle()
            && self.slots.iter().all(|s| {
                s.handle_valid()
                    && (s.source_handle != 0) == self.uses_source_handles()
                    && match TransportKind::try_from(self.kind) {
                        Ok(TransportKind::Dx12Surface | TransportKind::D2dSurface) => {
                            s.byte_capacity == 0
                        }
                        Ok(TransportKind::SharedBgra) => {
                            (4..=MAX_SURFACE_BYTES).contains(&s.byte_capacity)
                        }
                        _ => false,
                    }
            })
    }
    /// Verify geometry and byte capacity before mapping or displaying a slot.
    pub fn supports_frame(&self, frame: &FrameReady) -> bool {
        if !self.valid() || !frame.valid() {
            return false;
        }
        let lease = frame.lease.expect("validated frame");
        if lease.id.and_then(|id| id.stream) != self.stream {
            return false;
        }
        match TransportKind::try_from(self.kind) {
            Ok(TransportKind::PersistentSurface) => {
                lease.slot == 0
                    && frame.stride == 0
                    && self
                        .extent
                        .is_some_and(|size| size.contains(frame.width, frame.height))
                    && (frame.actual_renderer == RendererKind::Direct2d as i32
                        || frame.actual_gpu == GpuApi::Dx12 as i32)
            }
            Ok(TransportKind::Dx12Surface) => {
                frame.stride == 0 && frame.actual_renderer == RendererKind::Vello as i32
            }
            Ok(TransportKind::D2dSurface) => {
                frame.stride == 0 && frame.actual_renderer == RendererKind::Direct2d as i32
            }
            Ok(TransportKind::SharedBgra) => {
                frame.stride != 0
                    && frame.stride.is_multiple_of(4)
                    && u64::from(frame.stride) * u64::from(frame.height)
                        <= self.slots[lease.slot as usize].byte_capacity
            }
            _ => false,
        }
    }
}

impl Connect {
    pub fn valid(&self) -> bool {
        self.stream.is_some_and(StreamId::valid)
            && (!self.d2d_cpu_first || self.renderer == RendererKind::Direct2d as i32)
            && ((self.transport == TransportKind::PersistentSurface as i32)
                == self.extent.is_some())
            && match (
                TransportKind::try_from(self.transport),
                GpuApi::try_from(self.gpu),
                RendererKind::try_from(self.renderer),
            ) {
                (
                    Ok(TransportKind::PersistentSurface),
                    Ok(GpuApi::Auto | GpuApi::Dx12),
                    Ok(RendererKind::Vello),
                )
                | (
                    Ok(TransportKind::PersistentSurface),
                    Ok(GpuApi::Auto),
                    Ok(RendererKind::Direct2d),
                ) => {
                    !self.d2d_cpu_first
                        && self.byte_capacity == 0
                        && self.extent.is_some_and(SurfaceExtent::valid)
                }
                (
                    Ok(TransportKind::Dx12Surface),
                    Ok(GpuApi::Auto | GpuApi::Dx12),
                    Ok(RendererKind::Vello),
                ) => self.byte_capacity == 0,
                (Ok(TransportKind::D2dSurface), Ok(GpuApi::Auto), Ok(RendererKind::Direct2d)) => {
                    self.byte_capacity == 0
                }
                (Ok(TransportKind::RendererWindow), Ok(_), Ok(RendererKind::Vello))
                | (
                    Ok(TransportKind::RendererWindow),
                    Ok(GpuApi::Auto),
                    Ok(RendererKind::Direct2d),
                ) => self.byte_capacity == 0 && !self.allow_pull_handles,
                (Ok(TransportKind::SharedBgra), Ok(_), Ok(RendererKind::Vello))
                | (Ok(TransportKind::SharedBgra), Ok(GpuApi::Auto), Ok(RendererKind::Direct2d)) => {
                    (4..=MAX_SURFACE_BYTES).contains(&self.byte_capacity)
                }
                _ => false,
            }
    }
}
impl Lease {
    pub fn valid(self) -> bool {
        self.id.is_some_and(FrameId::valid) && (self.slot as usize) < SLOT_COUNT
    }
}

impl FrameReady {
    pub fn valid(&self) -> bool {
        if self.width == 0 || self.height == 0 || self.width > 8192 || self.height > 8192 {
            return false;
        }
        let min_stride = u64::from(self.width) * 4;
        let bytes = u64::from(self.height)
            * if self.stride == 0 {
                min_stride
            } else {
                u64::from(self.stride)
            };
        self.lease.is_some_and(Lease::valid)
            && match RendererKind::try_from(self.actual_renderer) {
                Ok(RendererKind::Vello) => GpuApi::try_from(self.actual_gpu).is_ok(),
                Ok(RendererKind::Direct2d) => self.actual_gpu == GpuApi::Auto as i32,
                _ => false,
            }
            && (self.stride == 0 || u64::from(self.stride) >= min_stride)
            && bytes <= MAX_SURFACE_BYTES
            && self.candidate_hits.len() <= MAX_CANDIDATES
            && self
                .candidate_hits
                .iter()
                .chain(&self.previous_page)
                .chain(&self.next_page)
                .all(|r| r.clipped(self.width, self.height))
    }
}

impl Envelope {
    pub fn new(payload: Payload) -> Self {
        Self {
            version: VERSION,
            payload: Some(payload),
        }
    }
    fn valid(&self) -> bool {
        self.version == VERSION
            && self.payload.as_ref().is_some_and(|p| match p {
                Payload::Offer(v) => v.valid(),
                Payload::Snapshot(v) => v.valid(),
                Payload::Ready(v) => v.valid(),
                Payload::Applied(v) => v.valid(),
                Payload::Release(v) => {
                    v.lease.is_some_and(Lease::valid)
                        && matches!(
                            ReleaseKind::try_from(v.kind),
                            Ok(ReleaseKind::Discarded | ReleaseKind::Retired)
                        )
                }
                Payload::Hide(v) => v.valid(),
                Payload::Close(v)
                | Payload::SurfaceHeartbeat(v)
                | Payload::HandlesAcquired(v)
                | Payload::HandlesConfirmed(v)
                | Payload::WindowReady(v) => v.valid(),
                Payload::WindowState(v) => v.id.is_some_and(FrameId::valid),
                Payload::WindowAction(v) => {
                    v.id.is_some_and(FrameId::valid)
                        && (1..=6).contains(&v.action)
                        && v.index < 1024
                        && (v.action <= 2 || v.index == 0)
                }
                Payload::Connect(v) => v.valid(),
                Payload::CopyPresented(v) | Payload::SurfacePresented(v) => v.valid(),
                Payload::CopyRejected(v) => {
                    v.id.is_some_and(FrameId::valid)
                        && matches!(
                            CopyRejectReason::try_from(v.reason),
                            Ok(CopyRejectReason::Geometry | CopyRejectReason::Presentation)
                        )
                }
            })
    }
    pub fn encode_packet(&self) -> Result<Vec<u8>, WireError> {
        if !self.valid() {
            return Err(WireError::InvalidMessage);
        }
        let len = self.encoded_len();
        if len > MAX_PACKET {
            return Err(WireError::InvalidLength);
        }
        let mut bytes = Vec::with_capacity(4 + len);
        bytes.extend_from_slice(&(len as u32).to_le_bytes());
        self.encode(&mut bytes)
            .map_err(|_| WireError::InvalidMessage)?;
        Ok(bytes)
    }
    pub fn decode_packet(bytes: &[u8]) -> Result<Self, WireError> {
        let prefix: [u8; 4] = bytes
            .get(..4)
            .ok_or(WireError::InvalidLength)?
            .try_into()
            .map_err(|_| WireError::InvalidLength)?;
        let len = packet_len(prefix)?;
        if bytes.len() != len + 4 {
            return Err(WireError::InvalidLength);
        }
        let value = Self::decode(&bytes[4..]).map_err(|_| WireError::InvalidMessage)?;
        if !value.valid() {
            return Err(WireError::InvalidMessage);
        }
        Ok(value)
    }
}

pub fn packet_len(prefix: [u8; 4]) -> Result<usize, WireError> {
    let len = u32::from_le_bytes(prefix) as usize;
    if len == 0 || len > MAX_PACKET {
        return Err(WireError::InvalidLength);
    }
    Ok(len)
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WireError {
    InvalidLength,
    InvalidMessage,
}

pub fn utf16le(units: &[u16]) -> Vec<u8> {
    units.iter().flat_map(|v| v.to_le_bytes()).collect()
}
pub fn decode_utf16le(bytes: &[u8]) -> Option<Vec<u16>> {
    bytes.len().is_multiple_of(2).then(|| {
        bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|v| u16::from_le_bytes([v[0], v[1]]))
            .collect()
    })
}
