//! Nonblocking TSF-side render transport. The compatibility path copies a
//! completed read-only BGRA slot into an owned image before returning the lease;
//! the compositor never sees the shared mapping. No Vello code enters the TIP.
use super::{
    WindowResources, remote_identity,
    remote_model::{SnapshotInput, encode_snapshot},
};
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
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::{
    io::split,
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
        ReleaseKind, RenderSnapshot, StreamId, TransportKind,
    },
};
use windows::Win32::Graphics::{
    Direct2D::{Common::*, *},
    Dxgi::{Common::*, DXGI_PRESENT},
};
use windows_sys::Win32::{
    Foundation::{FreeLibrary, HMODULE},
    Graphics::Gdi::InvalidateRect,
    System::{
        LibraryLoader::{GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GetModuleHandleExW},
        Memory::{FILE_MAP_READ, MapViewOfFile, UnmapViewOfFile},
        Pipes::{GetNamedPipeServerProcessId, GetNamedPipeServerSessionId},
        Threading::{
            FreeLibraryWhenCallbackReturns, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
            PTP_CALLBACK_INSTANCE, QueryFullProcessImageNameW, TrySubmitThreadpoolCallback,
        },
    },
};
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const IDLE_TIMEOUT: Duration = Duration::from_secs(5);
static NEXT: AtomicU64 = AtomicU64::new(1);

type FrameSlot = Arc<Mutex<Option<Image>>>;
struct Image {
    ready: FrameReady,
    pixels: Vec<u8>,
}

fn expected_renderer() -> io::Result<std::path::PathBuf> {
    use crate::registry::{RegistryView, registered_root};
    let base = registered_root(RegistryView::X86)?
        .or(registered_root(RegistryView::X64)?)
        .ok_or(io::ErrorKind::NotFound)?;
    base.join("weasel-renderer.exe").canonicalize()
}
fn authenticate(pipe: &NamedPipeClient, expected: &Path) -> io::Result<()> {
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
    // SAFETY: PID obtained from kernel, returned process handle owned.
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: successful OpenProcess transfers one owned handle.
    let process = unsafe { OwnedHandle::from_raw_handle(raw) };
    if remote_identity::user_sid(process.as_raw_handle())? != remote_identity::current_sid()? {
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
    Ok(())
}

struct Connection {
    stream: StreamId,
    requests: watch::Sender<Option<RenderSnapshot>>,
    presented: watch::Sender<Option<FrameId>>,
    result: FrameSlot,
}
impl Connection {
    fn start(
        hwnd: isize,
        mode: u8,
        #[cfg(test)] expected: Option<std::path::PathBuf>,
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
            rx,
            presented: presented_rx,
            result: result.clone(),
            #[cfg(test)]
            expected,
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
            requests,
            presented,
            result,
        })
    }
}
struct Context {
    module: usize,
    hwnd: isize,
    stream: StreamId,
    mode: u8,
    rx: watch::Receiver<Option<RenderSnapshot>>,
    presented: watch::Receiver<Option<FrameId>>,
    result: FrameSlot,
    #[cfg(test)]
    expected: Option<std::path::PathBuf>,
}
unsafe extern "system" fn run_callback(instance: PTP_CALLBACK_INSTANCE, raw: *mut c_void) {
    // SAFETY: one successful submission owns this unique allocation and module ref.
    let context = unsafe { Box::from_raw(raw.cast::<Context>()) };
    // SAFETY: callback instance is live and owns the module reference.
    unsafe {
        FreeLibraryWhenCallbackReturns(instance, context.module as HMODULE);
    }
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return;
        };
        let _ = runtime.block_on(run(*context));
    }));
}
async fn run(mut context: Context) -> Result<(), String> {
    #[cfg(test)]
    let expected = context
        .expected
        .clone()
        .map_or_else(expected_renderer, Ok)
        .map_err(|e| e.to_string())?;
    #[cfg(not(test))]
    let expected = expected_renderer().map_err(|e| e.to_string())?;
    let name = remote_identity::endpoint_name().map_err(|e| e.to_string())?;
    let mut options = ClientOptions::new();
    // Do not allow a spoofed pipe to impersonate an elevated host.
    options.security_qos_flags(0x0001_0000); // SECURITY_IDENTIFICATION
    let pipe = options.open(name).map_err(|e| e.to_string())?;
    authenticate(&pipe, &expected).map_err(|e| e.to_string())?;
    let (read, write) = split(pipe);
    let (mut reader, mut writer) = (Reader::new(read), Writer::new(write));
    let gpu = match context.mode {
        3 => GpuApi::Dx12,
        4 => GpuApi::Vulkan,
        _ => GpuApi::Auto,
    };
    let connect = Connect {
        stream: Some(context.stream),
        transport: TransportKind::SharedBgra as i32,
        gpu: gpu as i32,
        byte_capacity: MAX_SURFACE_BYTES,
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
        || offer.kind != TransportKind::SharedBgra as i32
    {
        return Err("unexpected authenticated offer".into());
    }
    // SAFETY: authenticated renderer duplicated only these owned read-only handles;
    // wire validation guarantees nonzero distinct values. Reject truncation.
    let mut handles = Vec::new();
    for slot in &offer.slots {
        let value = usize::try_from(slot.recipient_handle).map_err(|_| "handle width")?;
        // SAFETY: this authenticated slot transfers one owned kernel handle.
        handles.push(unsafe { OwnedHandle::from_raw_handle(value as *mut c_void) });
    }
    loop {
        let snapshot = loop {
            if context.presented.has_changed().map_err(|_| "closed")? {
                let value = *context.presented.borrow_and_update();
                if let Some(id) = value {
                    writer
                        .send(&Envelope::new(Payload::CopyPresented(id)), CONNECT_TIMEOUT)
                        .await
                        .map_err(|e| format!("{e:?}"))?;
                }
            }
            if context.rx.has_changed().map_err(|_| "closed")?
                && let Some(snapshot) = context.rx.borrow_and_update().clone()
            {
                break snapshot;
            }
            tokio::select! {
                changed = context.rx.changed() => {
                    changed.map_err(|_| "closed")?;
                    if let Some(snapshot) = context.rx.borrow_and_update().clone() { break snapshot; }
                }
                changed = context.presented.changed() => {
                    changed.map_err(|_| "closed")?;
                    let value = *context.presented.borrow_and_update();
                    if let Some(id) = value {
                        writer.send(&Envelope::new(Payload::CopyPresented(id)), CONNECT_TIMEOUT).await.map_err(|e| format!("{e:?}"))?;
                    }
                }
                _ = tokio::time::sleep(IDLE_TIMEOUT) => return Err("idle".into()),
            }
        };
        writer
            .send(
                &Envelope::new(Payload::Snapshot(Box::new(snapshot.clone()))),
                CONNECT_TIMEOUT,
            )
            .await
            .map_err(|e| format!("{e:?}"))?;
        let Some(Payload::Ready(ready)) = reader
            .receive(CONNECT_TIMEOUT)
            .await
            .map_err(|e| format!("{e:?}"))?
            .payload
        else {
            return Err("expected rendered frame".into());
        };
        if !offer.supports_frame(&ready)
            || ready.lease.and_then(|l| l.id) != snapshot.id
            || ready.stride != ready.width * 4
            || (gpu != GpuApi::Auto && ready.actual_gpu != gpu as i32)
        {
            return Err("invalid frame".into());
        }
        let lease = ready.lease.ok_or("missing lease")?;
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
        let pixels = unsafe { std::slice::from_raw_parts(view.Value.cast::<u8>(), bytes).to_vec() };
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
        // Superseded frames never enter the owner thread's presentation cache.
        if context.rx.borrow().as_ref().and_then(|s| s.id) == snapshot.id {
            if let Ok(mut slot) = context.result.lock() {
                *slot = Some(Image { ready, pixels });
            }
            // SAFETY: no pointer, ownership or callback crosses this asynchronous
            // notification. A destroyed/reused HWND cannot access our state.
            unsafe {
                InvalidateRect(context.hwnd as *mut _, null(), 0);
            }
        }
    }
}
#[derive(Clone, Copy, PartialEq)]
struct Key {
    revision: u64,
    anchor: Rect,
    work: Rect,
    dpi: u32,
    mode: u8,
    reversed: bool,
    hover: i32,
    bar_scale: f32,
}

#[derive(Default)]
pub(super) struct RemotePresenter {
    connection: Option<Connection>,
    key: Option<Key>,
    id: u64,
    image: Option<Image>,
    last_connection: Option<Instant>,
    #[cfg(test)]
    pub(in crate::graphics) expected: Option<std::path::PathBuf>,
}
impl RemotePresenter {
    pub(super) fn draw(
        &mut self,
        window: &mut WindowResources,
        frame: &CandidateFrame,
        request: super::bridge::RemoteDrawRequest,
    ) -> bool {
        let super::bridge::RemoteDrawRequest {
            hwnd,
            anchor,
            work,
            dpi,
            mode,
            reversed,
            hover,
            bar_scale,
        } = request;
        if !(2..=4).contains(&mode) || frame.hidden() {
            *self = Self::default();
            return false;
        }
        if self.key.is_some_and(|key| key.mode != mode) {
            *self = Self::default();
        }
        if self
            .connection
            .as_ref()
            .is_some_and(|c| c.requests.is_closed())
        {
            self.connection = None;
            self.key = None;
            self.image = None;
        }
        if self.connection.is_none() {
            if self
                .last_connection
                .is_some_and(|t| t.elapsed() < Duration::from_millis(250))
            {
                return false;
            }
            self.last_connection = Some(Instant::now());
            self.connection = Connection::start(
                hwnd,
                mode,
                #[cfg(test)]
                self.expected.clone(),
            );
        }
        let Some(connection) = &self.connection else {
            return false;
        };
        let key = Key {
            revision: frame.revision(),
            anchor,
            work,
            dpi,
            mode,
            reversed,
            hover,
            bar_scale,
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
            let Ok(mut snapshot) = encode_snapshot(SnapshotInput {
                id,
                content: frame.content(),
                status: frame.status(),
                style: frame.style(),
                anchor,
                work_area: work,
                dpi,
                pointer,
                reversed,
            }) else {
                return false;
            };
            snapshot.owner_presentation = true;
            snapshot.bar_scale = bar_scale;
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
            return false;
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
        let wire =
            |r: &crate::graphics::remote_client::RectWire| (r.left, r.top, r.right, r.bottom);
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
            return false;
        }
        // SAFETY: the completed owned BGRA image is independent of remote
        // mappings. The presentation target belongs to this owner UI thread.
        let result = unsafe {
            let bitmap = window.context.CreateBitmap(
                D2D_SIZE_U {
                    width: image.ready.width,
                    height: image.ready.height,
                },
                Some(image.pixels.as_ptr().cast()),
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
                window.swap_chain.Present(0, DXGI_PRESENT(0)).ok()
            })
        };
        if result.is_ok() {
            let id = image.ready.lease.and_then(|lease| lease.id);
            if *connection.presented.borrow() != id {
                connection.presented.send_replace(id);
            }
        }
        result.is_ok()
    }
}
type RectWire = weasel_ipc::render::wire::Rect;
