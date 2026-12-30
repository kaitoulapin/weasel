//! Nonblocking TSF-side render transport. The compatibility path copies a
//! completed read-only BGRA slot into an owned image before returning the lease;
//! the compositor never sees the shared mapping. No Vello code enters the TIP.
pub(in crate::graphics) mod external;
use super::{
    identity,
    model::{SnapshotInput, encode_snapshot},
};
use crate::graphics::{WindowResources, bridge::RemoteFrameState};
use std::{
    ffi::c_void,
    io,
    os::windows::{
        ffi::OsStringExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::Path,
    ptr::{null, null_mut},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncWrite, split},
    net::windows::named_pipe::{ClientOptions, NamedPipeClient},
    sync::watch,
};
use weasel_core::candidate::{
    frame::{CandidateFrame, PointerPoint},
    layout::Rect,
};
use weasel_ipc::render::{
    transport::{Reader, Writer},
    wire::{
        Connect, Envelope, FrameId, FrameReady, FrameRelease, GpuApi, MAX_SURFACE_BYTES, Payload,
        ReleaseKind, RenderSnapshot, StreamId, SurfaceExtent, TransportKind,
    },
};
use windows::Win32::Graphics::{
    Direct2D::{Common::*, *},
    DirectComposition::COMPOSITIONOBJECT_READ,
    Dxgi::Common::*,
};
use windows_sys::Win32::{
    Foundation::{
        DuplicateHandle, ERROR_FILE_NOT_FOUND, ERROR_PIPE_BUSY, FreeLibrary, HMODULE, STILL_ACTIVE,
    },
    System::{
        LibraryLoader::{GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GetModuleHandleExW},
        Memory::{FILE_MAP_READ, MapViewOfFile, UnmapViewOfFile},
        Pipes::{GetNamedPipeServerProcessId, GetNamedPipeServerSessionId},
        Threading::{
            CallbackMayRunLong, FreeLibraryWhenCallbackReturns, GetCurrentProcess,
            GetExitCodeProcess, PTP_CALLBACK_INSTANCE, QueryFullProcessImageNameW,
            TrySubmitThreadpoolCallback,
        },
    },
    UI::WindowsAndMessaging::{PostMessageW, WM_APP},
};
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const IDLE_TIMEOUT: Duration = Duration::from_secs(5);
const ENDPOINT_START_TIMEOUT: Duration = Duration::from_secs(2);
const ENDPOINT_RETRY_INTERVAL: Duration = Duration::from_millis(20);
// Power-of-two buckets absorb small candidate-size changes without reopening
// mappings. The negotiated capacity remains bounded by the wire limit.
const MIN_SLOT_BYTES: u64 = 256 * 1024;
#[cfg(not(test))]
static SURFACE_BACKOFF: Mutex<[Option<Instant>; 2]> = Mutex::new([None, None]);
fn prefer_surface(mode: u8) -> bool {
    if mode == 1 && !crate::system::version().is_ok_and(|(_, _, build)| build >= 22000) {
        return false;
    }
    if !matches!(mode, 1..=3) {
        return false;
    }
    #[cfg(not(test))]
    if SURFACE_BACKOFF
        .try_lock()
        .ok()
        .and_then(|state| state[usize::from(mode != 1)])
        .is_some_and(|failure| failure.elapsed() < Duration::from_secs(30))
    {
        return false;
    }
    true
}
fn surface_failure(mode: u8) {
    #[cfg(not(test))]
    if let Ok(mut state) = SURFACE_BACKOFF.try_lock() {
        state[usize::from(mode != 1)] = Some(Instant::now());
    }
    #[cfg(test)]
    let _ = mode;
}

fn slot_capacity(width: i32, height: i32) -> Option<u64> {
    if !(1..=8192).contains(&width) || !(1..=8192).contains(&height) {
        return None;
    }
    let bytes = u64::try_from(width).ok()? * u64::try_from(height).ok()? * 4;
    (bytes <= MAX_SURFACE_BYTES).then(|| bytes.next_power_of_two().max(MIN_SLOT_BYTES))
}
static NEXT: AtomicU64 = AtomicU64::new(1);

type FrameSlot = Arc<Mutex<Option<Image>>>;
struct Image {
    ready: FrameReady,
    data: ImageData,
}

enum ImageData {
    Bgra(Vec<u8>),
    Surface(Arc<OwnedHandle>),
}

mod connection;
use connection::Connection;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PresentationReport {
    id: FrameId,
    surface: bool,
    error: Option<weasel_ipc::render::wire::CopyRejectReason>,
}
impl PresentationReport {
    fn payload(self) -> Payload {
        match self.error {
            None if self.surface => Payload::SurfacePresented(self.id),
            None => Payload::CopyPresented(self.id),
            Some(reason) => Payload::CopyRejected(weasel_ipc::render::wire::CopyRejection {
                id: Some(self.id),
                reason: reason as i32,
            }),
        }
    }
}
mod worker;
use worker::{Context, run_callback};

pub(in crate::graphics) fn client_trace(mode: u8, error: &str) {
    if !cfg!(test) {
        crate::logging::client_event(mode, error);
    }
}
#[cfg(test)]
use connection::open_renderer_pipe;
#[cfg(test)]
use worker::flush_report;

#[derive(Clone, Copy, PartialEq)]
struct Key {
    revision: u64,
    work: Rect,
    dpi: u32,
    mode: u8,
    reversed: bool,
    hover: i32,
    bar_scale: f32,
    highlighted_override: i32,
}

#[derive(Default)]
pub(in crate::graphics) struct RemotePresenter {
    connection: Option<Connection>,
    retiring: Option<Connection>,
    shown_stream: Option<StreamId>,
    force_copy: bool,
    key: Option<Key>,
    id: u64,
    image: Option<Image>,
    last_connection: Option<Instant>,
    shown: bool,
    local_shown: bool,
    blanked: bool,
    #[cfg(test)]
    pub(in crate::graphics) expected: Option<std::path::PathBuf>,
    #[cfg(test)]
    pub(in crate::graphics) endpoint: Option<String>,
    #[cfg(test)]
    pub(in crate::graphics) test_direct: bool,
}
impl RemotePresenter {
    #[cfg(all(test, feature = "independent-renderer"))]
    pub(in crate::graphics) fn allocation(&self) -> Option<(StreamId, u64)> {
        self.connection
            .as_ref()
            .map(|c| (c.stream, c.byte_capacity))
    }

    pub(in crate::graphics) fn prepare(
        &mut self,
        frame: &CandidateFrame,
        request: crate::graphics::bridge::RemoteDrawRequest,
    ) -> RemoteFrameState {
        let crate::graphics::bridge::RemoteDrawRequest {
            hwnd,
            anchor,
            work,
            dpi,
            mode,
            reversed,
            hover,
            bar_scale,
            highlighted_override,
        } = request;
        let Some((backend_mode, _)) =
            weasel_core::render_backend::decode_independent_mode(mode).filter(|_| !frame.hidden())
        else {
            *self = Self::default();
            return RemoteFrameState::Inactive;
        };
        if self.key.is_some_and(|key| key.mode != mode) {
            self.connection = None;
            self.retiring = None;
            self.shown_stream = None;
            self.force_copy = false;
            self.key = None;
            self.image = None;
            self.last_connection = None;
            self.shown = false;
            self.local_shown = false;
            self.blanked = false;
        }
        let size = frame.layout().size;
        let Some(byte_capacity) = slot_capacity(size.width, size.height) else {
            self.connection = None;
            self.key = None;
            self.image = None;
            return RemoteFrameState::Failed;
        };
        let direct_allowed = prefer_surface(backend_mode) && !self.force_copy;
        #[cfg(test)]
        let direct_allowed = direct_allowed && self.test_direct;
        let direct_extent = direct_allowed.then(|| {
            let work_size = (
                (work.right.saturating_sub(work.left)).max(0) as u32,
                (work.bottom.saturating_sub(work.top)).max(0) as u32,
            );
            let (width, height) = crate::graphics::independent_surface_capacity(
                size.width as u32,
                size.height as u32,
                work_size,
            );
            SurfaceExtent { width, height }
        });
        // A larger frame needs a new authenticated stream and mapping pair.
        // Keep the high-water capacity when shrinking to avoid reconnect churn.
        if self.connection.as_ref().is_some_and(|c| match c.extent {
            Some(extent) => !extent.contains(size.width as u32, size.height as u32),
            None => c.byte_capacity < byte_capacity,
        }) {
            let old = self.connection.take();
            if old
                .as_ref()
                .is_some_and(|c| c.extent.is_some() && Some(c.stream) == self.shown_stream)
            {
                self.retiring = old;
            }
            self.key = None;
            self.image = None;
            self.last_connection = None;
        }
        if let Some(connection) = self.connection.as_ref() {
            let failed = connection.failed.load(Ordering::Acquire);
            if failed || connection.requests.is_closed() {
                let failed_direct = connection.extent.is_some();
                let renderer_exited = connection.renderer_exited.load(Ordering::Acquire);
                if self.shown_stream == Some(connection.stream) && failed_direct {
                    self.shown = false;
                    self.blanked = false;
                }
                self.connection = None;
                self.key = None;
                self.image = None;
                if renderer_exited {
                    self.last_connection = None;
                } else if failed && failed_direct {
                    surface_failure(backend_mode);
                    self.force_copy = true;
                    self.last_connection = None;
                } else if failed {
                    self.last_connection = Some(Instant::now());
                    return RemoteFrameState::Failed;
                } else {
                    self.last_connection = None;
                }
            }
        }
        if self.connection.is_none() {
            if self
                .last_connection
                .is_some_and(|t| t.elapsed() < Duration::from_millis(250))
            {
                return RemoteFrameState::Failed;
            }
            self.last_connection = Some(Instant::now());
            self.connection = Connection::start(
                hwnd,
                backend_mode,
                byte_capacity,
                if self.force_copy { None } else { direct_extent },
                #[cfg(test)]
                self.expected.clone(),
                #[cfg(test)]
                self.endpoint.clone(),
            );
        }
        let Some(connection) = &self.connection else {
            return RemoteFrameState::Failed;
        };
        let key = Key {
            revision: frame.revision(),
            work,
            dpi,
            mode,
            reversed,
            hover,
            bar_scale,
            highlighted_override,
        };
        if self.key != Some(key) {
            self.image = None;
            self.id = self.id.saturating_add(1);
            let id = FrameId {
                stream: Some(connection.stream),
                revision: self.id,
                input_revision: frame.revision(),
            };
            let pointer = usize::try_from(hover)
                .ok()
                .and_then(|i| frame.presentation(reversed).hits.get(i))
                .map(|rect| PointerPoint {
                    x: rect.left + (rect.right - rect.left) / 2,
                    y: rect.top + (rect.bottom - rect.top) / 2,
                });
            let mut snapshot = match encode_snapshot(SnapshotInput {
                id,
                content: frame.content(),
                status: frame.status(),
                style: frame.style(),
                anchor,
                work_area: work,
                dpi,
                pointer,
                reversed,
            }) {
                Ok(snapshot) => snapshot,
                Err(error) => {
                    client_trace(
                        mode,
                        &format!(
                            "snapshot rejected hwnd={hwnd:x} revision={} anchor_ordered={} work_ordered={} dpi={dpi}: {error}",
                            frame.revision(),
                            anchor.left <= anchor.right && anchor.top <= anchor.bottom,
                            work.left <= work.right && work.top <= work.bottom
                        ),
                    );
                    return RemoteFrameState::Failed;
                }
            };
            snapshot.owner_presentation = true;
            snapshot.host_layout = Some(super::model::encode_layout(frame.layout()));
            snapshot.bar_scale = bar_scale;
            // The wire snapshot is a drawing projection, not the logical input
            // frame. Retain the host layout and input revision, overriding only
            // the candidate to paint as highlighted while a press is active.
            if let Some(content) = snapshot.content.as_mut()
                && usize::try_from(highlighted_override).is_ok_and(|i| i < content.candidates.len())
            {
                content.highlighted = highlighted_override;
            }
            connection.requests.send_replace(Some(snapshot));
            self.key = Some(key);
        }
        if let Ok(mut result) = connection.result.try_lock()
            && let Some(image) = result.take().filter(|i| {
                i.ready
                    .lease
                    .and_then(|l| l.id)
                    .is_some_and(|id| id.revision == self.id)
            })
        {
            self.image = Some(image);
        }
        let Some(image) = &self.image else {
            return RemoteFrameState::Pending;
        };
        let size = frame.layout().size;
        // For this compatibility presenter, native geometry is the fallback
        // oracle. Do not display any remote pixels with different hit targets.
        let presentation = frame.presentation(reversed);
        let clip = |r: Rect| {
            (
                r.left.clamp(0, size.width),
                r.top.clamp(0, size.height),
                r.right.clamp(0, size.width),
                r.bottom.clamp(0, size.height),
            )
        };
        let wire = |r: &RectWire| (r.left, r.top, r.right, r.bottom);
        if image.ready.width != size.width as u32
            || image.ready.height != size.height as u32
            || image.ready.candidate_hits.len() != presentation.hits.len()
            || !image
                .ready
                .candidate_hits
                .iter()
                .zip(&presentation.hits)
                .all(|(a, b)| wire(a) == clip(*b))
            || image.ready.previous_page.as_ref().map(wire)
                != Some(clip(presentation.previous_page))
            || image.ready.next_page.as_ref().map(wire) != Some(clip(presentation.next_page))
        {
            client_trace(
                mode,
                &format!(
                    "geometry rejected hwnd={hwnd:x} revision={} expected={}x{} actual={}x{}",
                    frame.revision(),
                    size.width,
                    size.height,
                    image.ready.width,
                    image.ready.height
                ),
            );
            if let Some(id) = image.ready.lease.and_then(|lease| lease.id) {
                let report = PresentationReport {
                    id,
                    surface: connection.extent.is_some(),
                    error: Some(weasel_ipc::render::wire::CopyRejectReason::Geometry),
                };
                if *connection.presented.borrow() != Some(report) {
                    connection.presented.send_replace(Some(report));
                }
            }
            self.image = None;
            return RemoteFrameState::Failed;
        }
        RemoteFrameState::Ready
    }

    pub(in crate::graphics) fn ready(&self) -> bool {
        self.image.is_some()
    }
    pub(in crate::graphics) fn shown(&self) -> bool {
        self.shown
    }
    pub(in crate::graphics) fn retains_content(&self, strict: bool) -> bool {
        self.shown || (!strict && self.local_shown)
    }
    pub(in crate::graphics) fn invalidate_presentation(&mut self) {
        self.shown = false;
        self.local_shown = false;
    }
    pub(in crate::graphics) fn needs_blank(&self) -> bool {
        !self.blanked
    }
    pub(in crate::graphics) fn mark_blank(&mut self) {
        self.invalidate_presentation();
        self.shown_stream = None;
        self.retiring = None;
        self.blanked = true;
    }
    pub(in crate::graphics) fn mark_local(&mut self) {
        self.invalidate_presentation();
        self.shown_stream = None;
        self.retiring = None;
        self.blanked = false;
    }
    pub(in crate::graphics) fn mark_local_presented(&mut self) {
        self.mark_local();
        self.local_shown = true;
    }
    pub(in crate::graphics) fn present(&mut self, window: &mut WindowResources) -> bool {
        let (Some(connection), Some(image)) = (&self.connection, &self.image) else {
            return false;
        };
        // SAFETY: the completed owned BGRA image is independent of remote
        // mappings. The presentation target belongs to this owner UI thread.
        let result = match &image.data {
            ImageData::Surface(handle) => {
                window.attach_remote_surface(connection.stream, handle.clone())
            }
            // SAFETY: owned premultiplied BGRA extent validated by the protocol; UI-thread context.
            ImageData::Bgra(pixels) => unsafe {
                let bitmap = window.context.CreateBitmap(
                    D2D_SIZE_U {
                        width: image.ready.width,
                        height: image.ready.height,
                    },
                    Some(pixels.as_ptr().cast()),
                    image.ready.stride,
                    &D2D1_BITMAP_PROPERTIES1 {
                        pixelFormat: D2D1_PIXEL_FORMAT {
                            format: DXGI_FORMAT_B8G8R8A8_UNORM,
                            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                        },
                        dpiX: 96.0,
                        dpiY: 96.0,
                        ..Default::default()
                    },
                );
                bitmap.and_then(|bitmap| {
                    let target: &ID2D1RenderTarget = &window.context;
                    target.BeginDraw();
                    target.Clear(None);
                    target.DrawBitmap(
                        &bitmap,
                        None,
                        1.0,
                        D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                        None,
                    );
                    target.EndDraw(None, None)?;
                    window.present_composition(0)
                })
            },
        };
        if let Some(id) = image.ready.lease.and_then(|lease| lease.id) {
            let report = PresentationReport {
                id,
                surface: connection.extent.is_some(),
                error: if result.is_ok() {
                    None
                } else {
                    Some(weasel_ipc::render::wire::CopyRejectReason::Presentation)
                },
            };
            if *connection.presented.borrow() != Some(report) {
                connection.presented.send_replace(Some(report));
            }
        }
        if result.is_ok() {
            self.shown = true;
            self.local_shown = false;
            self.shown_stream = Some(connection.stream);
            self.retiring = None;
            self.blanked = false;
        } else if connection.extent.is_some() {
            if let Some((mode, _)) = self
                .key
                .and_then(|k| weasel_core::render_backend::decode_independent_mode(k.mode))
            {
                surface_failure(mode);
            }
            self.force_copy = true;
            self.connection = None;
            self.key = None;
            self.image = None;
            self.last_connection = None;
        }
        result.is_ok()
    }
}
type RectWire = weasel_ipc::render::wire::Rect;

#[cfg(test)]
mod tests;
