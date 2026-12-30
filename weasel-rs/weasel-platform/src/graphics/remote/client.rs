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

fn expected_renderer() -> io::Result<std::path::PathBuf> {
    use crate::registry::{RegistryView, registered_root};
    let base = registered_root(RegistryView::X86)?
        .or(registered_root(RegistryView::X64)?)
        .ok_or(io::ErrorKind::NotFound)?;
    base.join("weasel-renderer.exe").canonicalize()
}
fn authenticate(pipe: &NamedPipeClient, expected: &Path) -> io::Result<(OwnedHandle, bool)> {
    let mut pid = 0;
    let mut session = 0;
    // SAFETY: live connected pipe and writable scalar output.
    if unsafe {
        GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut pid) == 0
            || GetNamedPipeServerSessionId(pipe.as_raw_handle(), &mut session) == 0
    } || pid == 0
        || session != crate::process::session_id()?
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let (process, can_pull) = identity::open_peer_process(pid)?;
    if identity::user_sid(process.as_raw_handle())? != identity::current_sid()? {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let mut units = vec![0u16; 32768];
    let mut len = units.len() as u32;
    // SAFETY: owned process and writable UTF-16 buffer.
    if unsafe {
        QueryFullProcessImageNameW(process.as_raw_handle(), 0, units.as_mut_ptr(), &mut len)
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let image = std::path::PathBuf::from(std::ffi::OsString::from_wide(&units[..len as usize]))
        .canonicalize()?;
    let mut checked = 0;
    // SAFETY: verify pipe identity remains the same after image/token query.
    if image != expected
        // SAFETY: the connected pipe and output are still live.
        || unsafe { GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut checked) } == 0
        || checked != pid
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok((process, can_pull))
}

struct Connection {
    stream: StreamId,
    byte_capacity: u64,
    extent: Option<SurfaceExtent>,
    requests: watch::Sender<Option<RenderSnapshot>>,
    presented: watch::Sender<Option<PresentationReport>>,
    result: FrameSlot,
    external_mailbox: Arc<Mutex<external::Mailbox>>,
    failed: Arc<AtomicBool>,
    renderer_exited: Arc<AtomicBool>,
}
impl Connection {
    fn start(
        hwnd: isize,
        mode: u8,
        byte_capacity: u64,
        extent: Option<SurfaceExtent>,
        #[cfg(test)] expected: Option<std::path::PathBuf>,
        #[cfg(test)] endpoint: Option<String>,
    ) -> Option<Self> {
        let generation = NEXT.fetch_add(1, Ordering::Relaxed);
        let stream = StreamId {
            session: std::process::id(),
            connection_epoch: generation,
            context_generation: generation,
            window_generation: generation,
            surface_generation: generation,
        };
        if !stream.valid() {
            return None;
        }
        let (requests, rx) = watch::channel(None);
        let (presented, presented_rx) = watch::channel(None);
        let result = Arc::new(Mutex::new(None));
        let external_mailbox = Arc::new(Mutex::new(external::Mailbox::default()));
        let failed = Arc::new(AtomicBool::new(false));
        let renderer_exited = Arc::new(AtomicBool::new(false));
        // Hold an actual DLL reference until the Windows threadpool callback
        // has returned. TSF can otherwise unload while a request is in flight.
        let mut module: HMODULE = null_mut();
        // SAFETY: callback address is in our loaded native module.
        if unsafe {
            GetModuleHandleExW(
                GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
                run_callback as *const () as *const u16,
                &mut module,
            )
        } == 0
        {
            return None;
        }
        let context = Box::new(Context {
            module: module as usize,
            hwnd,
            stream,
            mode,
            byte_capacity,
            extent,
            rx,
            presented: presented_rx,
            result: result.clone(),
            external_mailbox: external_mailbox.clone(),
            failed: failed.clone(),
            renderer_exited: renderer_exited.clone(),
            #[cfg(test)]
            expected,
            #[cfg(test)]
            endpoint,
        });
        let raw = Box::into_raw(context);
        // SAFETY: successful submission transfers closure ownership to callback.
        if unsafe { TrySubmitThreadpoolCallback(Some(run_callback), raw.cast(), null()) } == 0 {
            // SAFETY: callback was not submitted, reclaim closure and reference.
            unsafe {
                drop(Box::from_raw(raw));
                FreeLibrary(module);
            }
            return None;
        }
        Some(Self {
            stream,
            byte_capacity,
            extent,
            requests,
            presented,
            result,
            external_mailbox,
            failed,
            renderer_exited,
        })
    }
}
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
struct Context {
    module: usize,
    hwnd: isize,
    stream: StreamId,
    mode: u8,
    byte_capacity: u64,
    extent: Option<SurfaceExtent>,
    rx: watch::Receiver<Option<RenderSnapshot>>,
    presented: watch::Receiver<Option<PresentationReport>>,
    result: FrameSlot,
    external_mailbox: Arc<Mutex<external::Mailbox>>,
    failed: Arc<AtomicBool>,
    renderer_exited: Arc<AtomicBool>,
    #[cfg(test)]
    expected: Option<std::path::PathBuf>,
    #[cfg(test)]
    endpoint: Option<String>,
}
unsafe extern "system" fn run_callback(instance: PTP_CALLBACK_INSTANCE, raw: *mut c_void) {
    // SAFETY: one successful submission owns this unique allocation and module ref.
    let context = unsafe { Box::from_raw(raw.cast::<Context>()) };
    // SAFETY: callback instance is live and owns the module reference.
    unsafe {
        FreeLibraryWhenCallbackReturns(instance, context.module as HMODULE);
        // This connection drives its own Tokio runtime for seconds. Let the
        // host's default threadpool compensate instead of treating it as a
        // short callback that would delay other work.
        CallbackMayRunLong(instance);
    }
    let hwnd = context.hwnd;
    let failed = context.failed.clone();
    let renderer_exited = context.renderer_exited.clone();
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            failed.store(true, Ordering::Release);
            // SAFETY: value-only notification to the owning window.
            unsafe {
                PostMessageW(hwnd as *mut _, WM_APP + 2, 0, 0);
            }
            return;
        };
        let mode = context.mode;
        let mut peer = None;
        #[cfg(test)]
        let fixture = context.endpoint.is_some();
        #[cfg(test)]
        let result = runtime.block_on(run(*context, &mut peer));
        #[cfg(not(test))]
        let result = runtime.block_on(async {
            let task = run(*context, &mut peer);
            tokio::pin!(task);
            let mut flush = tokio::time::interval(Duration::from_millis(500));
            flush.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    result = &mut task => break result,
                    _ = flush.tick(), if !cfg!(test) => crate::logging::flush_client_events(),
                }
            }
        });
        if let Err(error) = result
            && error != "idle"
            && error != "closed"
        {
            // The authenticated peer may have been deliberately stopped by
            // the supervisor. Do not poison surface capability for a process
            // lifetime change. A real in-process renderer failure remains
            // eligible for the existing fallback policy.
            if peer.as_ref().is_some_and(renderer_has_exited) {
                renderer_exited.store(true, Ordering::Release);
            }
            failed.store(true, Ordering::Release);
            // SAFETY: notification is value-only; obsolete HWNDs cannot access this connection.
            unsafe {
                PostMessageW(hwnd as *mut _, WM_APP + 2, 0, 0);
            }
            #[cfg(test)]
            if fixture {
                eprintln!("fixture render client: {error}");
                return;
            }
            client_trace(mode, &error);
        }
        if !cfg!(test) {
            crate::logging::flush_client_events();
        }
    }));
}

pub(in crate::graphics) fn client_trace(mode: u8, error: &str) {
    if !cfg!(test) {
        crate::logging::client_event(mode, error);
    }
}
async fn flush_report<W: AsyncWrite + Unpin>(
    reports: &mut watch::Receiver<Option<PresentationReport>>,
    last: &mut Option<PresentationReport>,
    writer: &mut Writer<W>,
) -> Result<(), String> {
    // borrow_and_update retains the last value even after the UI drops its
    // sender; has_changed would report Closed and lose a final visible frame.
    let report = *reports.borrow_and_update();
    if let Some(report) = report
        && Some(report) != *last
    {
        writer
            .send(&Envelope::new(report.payload()), CONNECT_TIMEOUT)
            .await
            .map_err(|e| format!("{e:?}"))?;
        *last = Some(report);
    }
    Ok(())
}
/// A hot enable or supervised restart may publish a new frame before the
/// renderer binds its pipe. Keep the latest frame pending on the existing
/// background connection worker rather than treating that race as a surface
/// failure. Genuine connection/identity failures retain the recovery policy.
async fn open_renderer_pipe(
    name: &str,
    requests: &watch::Receiver<Option<RenderSnapshot>>,
) -> Result<NamedPipeClient, String> {
    let mut options = ClientOptions::new();
    // Do not allow a spoofed pipe to impersonate an elevated host.
    options.security_qos_flags(0x0001_0000); // SECURITY_IDENTIFICATION
    let deadline = tokio::time::Instant::now() + ENDPOINT_START_TIMEOUT;
    loop {
        if requests.has_changed().is_err() {
            return Err("closed".into());
        }
        match options.open(name) {
            Ok(pipe) => return Ok(pipe),
            Err(error)
                if matches!(
                    error.raw_os_error().map(|code| code as u32),
                    Some(ERROR_FILE_NOT_FOUND | ERROR_PIPE_BUSY)
                ) && tokio::time::Instant::now() < deadline =>
            {
                tokio::time::sleep_until(
                    (tokio::time::Instant::now() + ENDPOINT_RETRY_INTERVAL).min(deadline),
                )
                .await;
            }
            Err(error) => return Err(error.to_string()),
        }
    }
}

fn renderer_has_exited(peer: &OwnedHandle) -> bool {
    // A broken pipe can become observable slightly before process teardown.
    // Give the kernel a brief grace period on the background callback only;
    // never wait on the input/paint thread or broaden the authenticated rights.
    for attempt in 0..4 {
        let mut code = 0;
        // SAFETY: authenticated handle has PROCESS_QUERY_LIMITED_INFORMATION.
        if unsafe { GetExitCodeProcess(peer.as_raw_handle(), &mut code) } == 0 {
            return false;
        }
        if code != STILL_ACTIVE as u32 {
            return true;
        }
        if attempt < 3 {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    false
}

async fn run(mut context: Context, peer_slot: &mut Option<OwnedHandle>) -> Result<(), String> {
    #[cfg(test)]
    let expected = context
        .expected
        .clone()
        .map_or_else(expected_renderer, Ok)
        .map_err(|e| e.to_string())?;
    #[cfg(not(test))]
    let expected = expected_renderer().map_err(|e| e.to_string())?;
    #[cfg(test)]
    let name = context
        .endpoint
        .clone()
        .map_or_else(identity::endpoint_name, Ok)
        .map_err(|e| e.to_string())?;
    #[cfg(not(test))]
    let name = identity::endpoint_name().map_err(|e| e.to_string())?;
    let pipe = open_renderer_pipe(&name, &context.rx).await?;
    let (peer, can_pull) = authenticate(&pipe, &expected).map_err(|e| e.to_string())?;
    let peer = peer_slot.insert(peer);
    let (read, write) = split(pipe);
    let (mut reader, mut writer) = (Reader::new(read), Writer::new(write));
    let gpu = match context.mode {
        3 => GpuApi::Dx12,
        4 => GpuApi::Vulkan,
        _ => GpuApi::Auto,
    };
    if context.byte_capacity == 0 && context.extent.is_none() {
        return external::run(context, reader, writer, gpu).await;
    }
    let direct = context.extent.is_some();
    let connect = Connect {
        extent: context.extent,
        stream: Some(context.stream),
        transport: if direct {
            TransportKind::PersistentSurface
        } else {
            TransportKind::SharedBgra
        } as i32,
        gpu: gpu as i32,
        byte_capacity: if direct { 0 } else { context.byte_capacity },
        d2d_cpu_first: context.mode == 9,
        allow_pull_handles: can_pull,
        renderer: if matches!(context.mode, 1 | 9) {
            weasel_ipc::render::wire::RendererKind::Direct2d
        } else {
            weasel_ipc::render::wire::RendererKind::Vello
        } as i32,
    };
    writer
        .send(&Envelope::new(Payload::Connect(connect)), CONNECT_TIMEOUT)
        .await
        .map_err(|e| format!("{e:?}"))?;
    let Some(Payload::Offer(offer)) = reader
        .receive(CONNECT_TIMEOUT)
        .await
        .map_err(|e| format!("{e:?}"))?
        .payload
    else {
        return Err("missing authenticated offer".into());
    };
    if !offer.valid()
        || offer.stream != Some(context.stream)
        || offer.kind != connect.transport
        || offer.extent != connect.extent
    {
        return Err("unexpected authenticated offer".into());
    }
    let pull = offer.uses_source_handles();
    if pull && !can_pull {
        return Err("unexpected source handle offer".into());
    }
    let mut handles = Vec::new();
    for slot in &offer.slots {
        let handle = if pull {
            let source = usize::try_from(slot.source_handle).map_err(|_| "source handle width")?;
            if source == 0 || source > isize::MAX as usize {
                return Err("invalid source handle".into());
            }
            let mut local = null_mut();
            let access = if direct {
                COMPOSITIONOBJECT_READ as u32
            } else {
                FILE_MAP_READ
            };
            // SAFETY: retain the authenticated process handle for this transfer;
            // the sender owns a live read-only export pending acknowledgement.
            // Duplicate only read access into this process, never close its handle.
            if unsafe {
                DuplicateHandle(
                    peer.as_raw_handle(),
                    source as _,
                    GetCurrentProcess(),
                    &mut local,
                    access,
                    0,
                    0,
                )
            } == 0
            {
                return Err(format!(
                    "pull render handle: {}",
                    io::Error::last_os_error()
                ));
            }
            // SAFETY: a successful duplication created a new owned local handle.
            unsafe { OwnedHandle::from_raw_handle(local) }
        } else {
            let value = usize::try_from(slot.recipient_handle).map_err(|_| "handle width")?;
            // SAFETY: authenticated renderer pushed an owned read-only handle;
            // wire validation guarantees nonzero distinct values.
            unsafe { OwnedHandle::from_raw_handle(value as *mut c_void) }
        };
        handles.push(Arc::new(handle));
    }
    if pull {
        writer
            .send(
                &Envelope::new(Payload::HandlesAcquired(context.stream)),
                CONNECT_TIMEOUT,
            )
            .await
            .map_err(|e| format!("{e:?}"))?;
        let confirmed = reader
            .receive(CONNECT_TIMEOUT)
            .await
            .map_err(|e| format!("{e:?}"))?;
        if confirmed.payload != Some(Payload::HandlesConfirmed(context.stream)) {
            return Err("source handle offer not confirmed".into());
        }
    }
    let mut closed = context.rx.clone();
    let mut last_report = None;
    loop {
        let snapshot = loop {
            flush_report(&mut context.presented, &mut last_report, &mut writer).await?;
            match context.rx.has_changed() {
                Ok(true) => {
                    if let Some(snapshot) = context.rx.borrow_and_update().clone() {
                        break snapshot;
                    }
                }
                Ok(false) => {}
                Err(_) => return Ok(()),
            }
            tokio::select! {
                changed = context.rx.changed() => {
                    if changed.is_err() {
                        flush_report(&mut context.presented, &mut last_report, &mut writer).await?;
                        return Ok(());
                    }
                    if let Some(snapshot) = context.rx.borrow_and_update().clone() { break snapshot; }
                }
                changed = context.presented.changed() => {
                    flush_report(&mut context.presented, &mut last_report, &mut writer).await?;
                    if changed.is_err() { return Ok(()); }
                }
                _ = tokio::time::sleep(IDLE_TIMEOUT) => {
                    if !direct { return Err("idle".into()); }
                    writer.send(&Envelope::new(Payload::SurfaceHeartbeat(context.stream)), CONNECT_TIMEOUT)
                        .await.map_err(|e|format!("{e:?}"))?;
                },
            }
        };
        writer
            .send(
                &Envelope::new(Payload::Snapshot(Box::new(snapshot.clone()))),
                CONNECT_TIMEOUT,
            )
            .await
            .map_err(|e| format!("{e:?}"))?;
        let received = tokio::select! {
            result = reader.receive(Duration::from_secs(15)) => result.map_err(|e| format!("{e:?}"))?,
            _ = closed.wait_for(|_| false) => {
                flush_report(&mut context.presented, &mut last_report, &mut writer).await?;
                return Ok(());
            },
        };
        let Some(Payload::Ready(ready)) = received.payload else {
            return Err("expected rendered frame".into());
        };
        if !offer.supports_frame(&ready)
            || ready.lease.and_then(|l| l.id) != snapshot.id
            || ready.stride != if direct { 0 } else { ready.width * 4 }
            || ready.actual_renderer != connect.renderer
            || (gpu != GpuApi::Auto && ready.actual_gpu != gpu as i32)
        {
            return Err("invalid frame".into());
        }
        let lease = ready.lease.ok_or("missing lease")?;
        let data = if direct {
            ImageData::Surface(handles[0].clone())
        } else {
            let bytes = ready.stride as usize * ready.height as usize;
            // SAFETY: mapping handle is received from authenticated peer and extent
            // is bounded by slot capacity. Copy before releasing; no borrowed pixels
            // enter the UI, no compositor ever reads or attaches this mapping.
            let view = unsafe {
                MapViewOfFile(
                    handles[lease.slot as usize].as_raw_handle(),
                    FILE_MAP_READ,
                    0,
                    0,
                    bytes,
                )
            };
            if view.Value.is_null() {
                return Err(io::Error::last_os_error().to_string());
            }
            // SAFETY: successful mapping covers bytes; read is exclusive until release.
            let pixels =
                unsafe { std::slice::from_raw_parts(view.Value.cast::<u8>(), bytes).to_vec() };
            // SAFETY: this exact view is owned and no references remain.
            unsafe {
                UnmapViewOfFile(view);
            }
            writer
                .send(
                    &Envelope::new(Payload::Release(FrameRelease {
                        lease: Some(lease),
                        kind: ReleaseKind::Discarded as i32,
                    })),
                    CONNECT_TIMEOUT,
                )
                .await
                .map_err(|e| format!("{e:?}"))?;
            ImageData::Bgra(pixels)
        };
        // Superseded frames never enter the owner thread's presentation cache.
        if context.rx.borrow().as_ref().and_then(|s| s.id) == snapshot.id {
            if let Ok(mut slot) = context.result.lock() {
                *slot = Some(Image { ready, data });
            }
            // SAFETY: no pointer, ownership or callback crosses this asynchronous
            // notification. A destroyed/reused HWND cannot access our state.
            unsafe {
                PostMessageW(context.hwnd as *mut _, WM_APP + 2, 0, 0);
            }
        }
    }
}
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
mod tests {
    use super::*;
    #[tokio::test(flavor = "current_thread")]
    async fn initial_pipe_open_waits_for_delayed_endpoint_and_cancels_on_close() {
        use tokio::net::windows::named_pipe::ServerOptions;
        let name = format!(
            r"\\.\pipe\RabbitRendererColdTest-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let (tx, rx) = watch::channel(None);
        // Poll the actual client before the endpoint exists. Creating it later
        // must not require a new stream or turn a wait into a render failure.
        let open = open_renderer_pipe(&name, &rx);
        tokio::pin!(open);
        tokio::select! {
            result = &mut open => panic!("premature endpoint result: {result:?}"),
            _ = tokio::time::sleep(Duration::from_millis(100)) => {}
        }
        let server = ServerOptions::new()
            .first_pipe_instance(true)
            .create(&name)
            .unwrap();
        let (client, connected) = tokio::join!(open, server.connect());
        assert!(client.is_ok());
        connected.unwrap();
        drop(client);
        drop(server);
        drop(tx);
        assert_eq!(open_renderer_pipe(&name, &rx).await.unwrap_err(), "closed");
    }

    #[test]
    fn slot_capacity_tracks_candidate_extent() {
        assert_eq!(slot_capacity(396, 80), Some(MIN_SLOT_BYTES));
        assert_eq!(slot_capacity(1, 1), Some(MIN_SLOT_BYTES));
        assert_eq!(slot_capacity(512, 128), Some(MIN_SLOT_BYTES));
        assert_eq!(slot_capacity(513, 128), Some(MIN_SLOT_BYTES * 2));
        assert_eq!(slot_capacity(8192, 2048), Some(MAX_SURFACE_BYTES));
        assert_eq!(slot_capacity(8192, 2049), None);
        assert_eq!(slot_capacity(8193, 1), None);
        assert_eq!(slot_capacity(0, 10), None);
        assert_eq!(slot_capacity(-1, 10), None);
        assert_eq!(slot_capacity(i32::MAX, i32::MAX), None);
    }

    #[test]
    fn retention_tracks_successful_presentation_and_strict_policy() {
        let mut remote = RemotePresenter::default();
        assert!(!remote.retains_content(false));
        remote.mark_local();
        assert!(!remote.retains_content(false));
        remote.mark_local_presented();
        assert!(remote.retains_content(false));
        assert!(!remote.retains_content(true));
        remote.mark_blank();
        assert!(!remote.retains_content(false));
        remote.shown = true;
        assert!(remote.retains_content(true));
        remote.invalidate_presentation();
        assert!(!remote.retains_content(true));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn last_presentation_report_survives_owner_close() {
        let stream = StreamId {
            session: 1,
            connection_epoch: 1,
            context_generation: 1,
            window_generation: 1,
            surface_generation: 1,
        };
        let id = FrameId {
            stream: Some(stream),
            revision: 3,
            input_revision: 3,
        };
        let (tx, mut reports) = watch::channel(None);
        tx.send_replace(Some(PresentationReport {
            id,
            surface: false,
            error: None,
        }));
        drop(tx);
        let (client, server) = tokio::io::duplex(1024);
        let mut writer = Writer::new(client);
        let mut reader = Reader::new(server);
        let mut last = None;
        flush_report(&mut reports, &mut last, &mut writer)
            .await
            .unwrap();
        assert_eq!(
            reader
                .receive(Duration::from_secs(1))
                .await
                .unwrap()
                .payload,
            Some(Payload::CopyPresented(id))
        );
        assert_eq!(
            last,
            Some(PresentationReport {
                id,
                surface: false,
                error: None
            })
        );
    }
}
