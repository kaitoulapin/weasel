//! Renderer-owned endpoint. The peer sends a logical request, never kernel
//! handles. Only this process creates the graphics/mapping resources.
use super::{RendererBackend, serve};
pub use crate::graphics::remote::identity::endpoint_name;
use crate::graphics::remote::identity::{LocalAlloc, current_sid, user_sid};
use std::{
    io,
    mem::size_of,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::null_mut,
    time::Duration,
};
use tokio::{
    io::split,
    net::windows::named_pipe::{NamedPipeServer, ServerOptions},
    sync::Semaphore,
};
use weasel_core::render_backend::{RendererPriority, VelloGpuBackend};
use weasel_ipc::render::{
    transport::{Reader, Writer},
    wire::{
        Connect, Envelope, GpuApi, Payload, SLOT_COUNT, SlotOffer, SurfaceOffer, TransportKind,
    },
};
use windows::Win32::Graphics::DirectComposition::{
    COMPOSITIONOBJECT_READ, COMPOSITIONOBJECT_WRITE, DCompositionCreateSurfaceHandle,
};
use windows_sys::Win32::{
    Foundation::{
        DUPLICATE_CLOSE_SOURCE, DUPLICATE_SAME_ACCESS, DuplicateHandle, HANDLE,
        INVALID_HANDLE_VALUE,
    },
    Security::{
        Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1},
        SECURITY_ATTRIBUTES,
    },
    System::{
        Memory::{CreateFileMappingW, FILE_MAP_READ, PAGE_READWRITE},
        Pipes::{GetNamedPipeClientProcessId, GetNamedPipeClientSessionId},
        Threading::{
            ABOVE_NORMAL_PRIORITY_CLASS, GetCurrentProcess, GetPriorityClass, HIGH_PRIORITY_CLASS,
            NORMAL_PRIORITY_CLASS, OpenProcess, PROCESS_DUP_HANDLE,
            PROCESS_QUERY_LIMITED_INFORMATION, SetPriorityClass,
        },
    },
};
const HANDSHAKE: Duration = Duration::from_secs(5);
const MAX_CONNECTIONS: usize = 4;

struct PipeAcl {
    attributes: SECURITY_ATTRIBUTES,
    _descriptor: LocalAlloc,
}
impl PipeAcl {
    fn new(sid: &str) -> io::Result<Self> {
        // Explicit same-user DACL; no world/AppContainer or low-integrity grant.
        // Unsupported host integrity levels will use local Direct2D.
        let sddl: Vec<u16> = format!("D:P(A;;GA;;;{sid})")
            .encode_utf16()
            .chain([0])
            .collect();
        let mut descriptor = null_mut();
        // SAFETY: string is terminated, outputs writable; descriptor belongs to caller.
        if unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            attributes: SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor,
                bInheritHandle: 0,
            },
            _descriptor: LocalAlloc(descriptor),
        })
    }
    fn create(&mut self, name: &str, first: bool) -> io::Result<NamedPipeServer> {
        // SAFETY: descriptor and attributes remain live for synchronous creation;
        // returned pipe handle is independently owned by Tokio.
        unsafe {
            ServerOptions::new()
                .first_pipe_instance(first)
                .reject_remote_clients(true)
                .create_with_security_attributes_raw(
                    name,
                    std::ptr::from_mut(&mut self.attributes).cast(),
                )
        }
    }
}
fn authenticated_peer(
    pipe: &NamedPipeServer,
    expected_sid: &str,
    expected_session: u32,
) -> io::Result<OwnedHandle> {
    let mut pid = 0;
    let mut session = 0;
    // SAFETY: the connected pipe and output pointers are live.
    let ok = unsafe {
        GetNamedPipeClientProcessId(pipe.as_raw_handle(), &mut pid) != 0
            && GetNamedPipeClientSessionId(pipe.as_raw_handle(), &mut session) != 0
    };
    if !ok || pid == 0 {
        return Err(io::Error::last_os_error());
    }
    if session != expected_session {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    // SAFETY: PID came from the kernel, not a wire message; returned handle owned by caller.
    let raw = unsafe {
        OpenProcess(
            PROCESS_DUP_HANDLE | PROCESS_QUERY_LIMITED_INFORMATION,
            0,
            pid,
        )
    };
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: OpenProcess succeeded.
    let process = unsafe { OwnedHandle::from_raw_handle(raw) };
    if user_sid(process.as_raw_handle())? != expected_sid {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    // Recheck the pipe peer after opening the process and querying its token.
    let mut checked = 0;
    // SAFETY: the pipe is still live, output is writable.
    if unsafe { GetNamedPipeClientProcessId(pipe.as_raw_handle(), &mut checked) } == 0
        || checked != pid
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(process)
}
fn resource(connect: &Connect) -> io::Result<OwnedHandle> {
    match TransportKind::try_from(connect.transport) {
        Ok(
            TransportKind::Dx12Surface
            | TransportKind::D2dSurface
            | TransportKind::PersistentSurface,
        ) => {
            // SAFETY: creates a new process-owned non-inheritable surface handle.
            let raw = unsafe {
                DCompositionCreateSurfaceHandle(
                    (COMPOSITIONOBJECT_READ | COMPOSITIONOBJECT_WRITE) as u32,
                    None,
                )
            }
            .map_err(io::Error::other)?;
            // SAFETY: ownership transferred by the API.
            Ok(unsafe { OwnedHandle::from_raw_handle(raw.0) })
        }
        Ok(TransportKind::SharedBgra) => {
            let capacity =
                u32::try_from(connect.byte_capacity).map_err(|_| io::ErrorKind::InvalidInput)?;
            // SAFETY: private page-file-backed mapping, capacity already validated.
            let raw = unsafe {
                CreateFileMappingW(
                    INVALID_HANDLE_VALUE,
                    std::ptr::null(),
                    PAGE_READWRITE,
                    0,
                    capacity,
                    std::ptr::null(),
                )
            };
            if raw.is_null() {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: successful creation transfers ownership.
            Ok(unsafe { OwnedHandle::from_raw_handle(raw) })
        }
        _ => Err(io::ErrorKind::InvalidInput.into()),
    }
}
struct RemoteTransfer<'a> {
    peer: &'a OwnedHandle,
    pending: Vec<HANDLE>,
}
impl RemoteTransfer<'_> {
    fn duplicate_read(&mut self, handle: &OwnedHandle, access: u32) -> io::Result<u64> {
        let mut remote = null_mut();
        // SAFETY: source and verified target process handles live; output valid.
        let ok = unsafe {
            DuplicateHandle(
                GetCurrentProcess(),
                handle.as_raw_handle(),
                self.peer.as_raw_handle(),
                &mut remote,
                access,
                0,
                0,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        self.pending.push(remote);
        Ok(remote as usize as u64)
    }
    fn commit(mut self) {
        self.pending.clear();
    }
}
impl Drop for RemoteTransfer<'_> {
    fn drop(&mut self) {
        for value in self.pending.drain(..) {
            let mut local = null_mut();
            // SAFETY: close a handle created by this exact incomplete transfer in the
            // live target process. The incomplete/failed packet is not a valid offer.
            let ok = unsafe {
                DuplicateHandle(
                    self.peer.as_raw_handle(),
                    value,
                    GetCurrentProcess(),
                    &mut local,
                    0,
                    0,
                    DUPLICATE_CLOSE_SOURCE | DUPLICATE_SAME_ACCESS,
                )
            };
            if ok != 0 && !local.is_null() {
                // SAFETY: successful duplication returned an owned local handle.
                drop(unsafe { OwnedHandle::from_raw_handle(local) });
            }
        }
    }
}
async fn accept_candidate(
    pipe: NamedPipeServer,
    sid: String,
    session: u32,
    allow_persistent: bool,
) -> Result<(), String> {
    let peer = authenticated_peer(&pipe, &sid, session).map_err(|e| e.to_string())?;
    let (read, write) = split(pipe);
    let mut reader = Reader::new(read);
    let mut writer = Writer::new(write);
    let envelope = reader
        .receive(HANDSHAKE)
        .await
        .map_err(|e| format!("{e:?}"))?;
    let Some(Payload::Connect(connect)) = envelope.payload else {
        return Err("expected renderer connect request".into());
    };
    if !connect.valid() {
        return Err("invalid connection request".into());
    }
    let kind = TransportKind::try_from(connect.transport).map_err(|_| "invalid transport")?;
    let backend = match weasel_ipc::render::wire::RendererKind::try_from(connect.renderer)
        .map_err(|_| "invalid renderer")?
    {
        weasel_ipc::render::wire::RendererKind::Direct2d => {
            RendererBackend::Direct2d(if connect.d2d_cpu_first {
                weasel_core::render_backend::D2dDevicePreference::CpuFirst
            } else {
                weasel_core::render_backend::D2dDevicePreference::GpuFirst
            })
        }
        weasel_ipc::render::wire::RendererKind::Vello => RendererBackend::Vello(
            match GpuApi::try_from(connect.gpu).map_err(|_| "invalid GPU API")? {
                GpuApi::Auto => VelloGpuBackend::Auto,
                GpuApi::Dx12 => VelloGpuBackend::Dx12,
                GpuApi::Vulkan => VelloGpuBackend::Vulkan,
            },
        ),
    };
    if kind == TransportKind::PersistentSurface {
        if !allow_persistent {
            return Err("fixture surface capability unavailable".into());
        }
        let handle = resource(&connect).map_err(|e| e.to_string())?;
        let mut transfer = RemoteTransfer {
            peer: &peer,
            pending: Vec::with_capacity(1),
        };
        let offer = SurfaceOffer {
            stream: connect.stream,
            kind: connect.transport,
            extent: connect.extent,
            slots: vec![SlotOffer {
                slot: 0,
                recipient_handle: transfer
                    .duplicate_read(&handle, COMPOSITIONOBJECT_READ as u32)
                    .map_err(|e| e.to_string())?,
                byte_capacity: 0,
            }],
        };
        writer
            .send(&Envelope::new(Payload::Offer(offer.clone())), HANDSHAKE)
            .await
            .map_err(|e| format!("{e:?}"))?;
        transfer.commit();
        return super::persistent::serve(reader, writer, offer, handle, backend).await;
    }
    let handles = [
        resource(&connect).map_err(|e| e.to_string())?,
        resource(&connect).map_err(|e| e.to_string())?,
    ];
    let mut transfer = RemoteTransfer {
        peer: &peer,
        pending: Vec::with_capacity(SLOT_COUNT),
    };
    let mut remote_slots = Vec::with_capacity(SLOT_COUNT);
    let mut local_slots = Vec::with_capacity(SLOT_COUNT);
    for (i, h) in handles.iter().enumerate() {
        let read_access = if matches!(kind, TransportKind::Dx12Surface | TransportKind::D2dSurface)
        {
            COMPOSITIONOBJECT_READ as u32
        } else {
            FILE_MAP_READ
        };
        remote_slots.push(SlotOffer {
            slot: i as u32,
            recipient_handle: transfer
                .duplicate_read(h, read_access)
                .map_err(|e| e.to_string())?,
            byte_capacity: connect.byte_capacity,
        });
        local_slots.push(SlotOffer {
            slot: i as u32,
            recipient_handle: h.as_raw_handle() as usize as u64,
            byte_capacity: connect.byte_capacity,
        });
    }
    let remote_offer = SurfaceOffer {
        extent: None,
        stream: connect.stream,
        kind: connect.transport,
        slots: remote_slots,
    };
    writer
        .send(&Envelope::new(Payload::Offer(remote_offer)), HANDSHAKE)
        .await
        .map_err(|e| format!("{e:?}"))?;
    transfer.commit();
    let local_offer = SurfaceOffer {
        extent: None,
        stream: connect.stream,
        kind: connect.transport,
        slots: local_slots,
    };
    // SAFETY: the renderer created both local handles itself, and the peer
    // owns only reading rights. The slot protocol controls their publication.
    unsafe { serve(reader, writer, local_offer, handles, backend).await }
}
/// Starts the per-user, per-logon-session renderer endpoint. The first pipe
/// instance prevents duplicate renderers. Only this process allocates surfaces.
pub fn run_endpoint() -> Result<(), String> {
    run_endpoint_named(
        endpoint_name().map_err(|e| e.to_string())?,
        None,
        true,
        None,
    )
}

/// Warm the configured device asynchronously after the authenticated endpoint is bound.
pub fn run_managed_endpoint(mode: u8, priority: RendererPriority) -> Result<(), String> {
    run_endpoint_named(
        endpoint_name().map_err(|e| e.to_string())?,
        RendererBackend::from_render_mode(mode),
        true,
        Some(priority),
    )
}
/// An isolated same-user endpoint for real-process developer fixtures.
/// The production TIP does not accept alternate endpoint names.
pub fn run_fixture_endpoint(nonce: u64) -> Result<(), String> {
    if nonce == 0 {
        return Err("invalid fixture endpoint nonce".into());
    }
    run_warm_fixture_endpoint(nonce, 0)
}
pub fn run_warm_fixture_endpoint(nonce: u64, mode: u8) -> Result<(), String> {
    run_priority_fixture_endpoint(nonce, mode, None)
}

/// The isolated fixture exercises exactly the same process priority selection.
pub fn run_priority_fixture_endpoint(
    nonce: u64,
    mode: u8,
    priority: Option<RendererPriority>,
) -> Result<(), String> {
    if nonce == 0 {
        return Err("invalid fixture endpoint nonce".into());
    }
    run_endpoint_named(
        format!(
            "{}-fixture-{nonce}",
            endpoint_name().map_err(|e| e.to_string())?
        ),
        RendererBackend::from_render_mode(mode),
        std::env::var_os("WEASEL_TEST_DISABLE_PERSISTENT").is_none(),
        priority,
    )
}
fn run_endpoint_named(
    name: String,
    initial: Option<RendererBackend>,
    allow_persistent: bool,
    priority: Option<RendererPriority>,
) -> Result<(), String> {
    // The independent renderer does brief interactive work, but is not
    // part of the foreground input host. A modest process-wide boost also
    // covers the WARP driver's CPU worker threads. Never boost an injected TIP
    // or use REALTIME. Unmanaged/legacy fixtures preserve an externally chosen
    // non-normal class; explicitly managed preferences always take precedence.
    // SAFETY: the pseudo-handle is this dedicated renderer process only.
    unsafe {
        let process = GetCurrentProcess();
        let current = GetPriorityClass(process);
        let requested = priority.map_or_else(
            || {
                if current == NORMAL_PRIORITY_CLASS {
                    ABOVE_NORMAL_PRIORITY_CLASS
                } else {
                    current
                }
            },
            |priority| match priority {
                RendererPriority::Normal => NORMAL_PRIORITY_CLASS,
                RendererPriority::AboveNormal => ABOVE_NORMAL_PRIORITY_CLASS,
                RendererPriority::High => HIGH_PRIORITY_CLASS,
            },
        );
        if requested != 0 && current != requested && SetPriorityClass(process, requested) == 0 {
            eprintln!(
                "renderer scheduling priority unchanged: {}",
                io::Error::last_os_error()
            );
        }
    }
    let _sta = crate::process::Sta::new().map_err(|e| format!("endpoint COM STA: {e:#x}"))?;
    let sid = current_sid().map_err(|e| e.to_string())?;
    let session = crate::process::session_id().map_err(|e| e.to_string())?;
    let mut acl = PipeAcl::new(&sid).map_err(|e| e.to_string())?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let local = tokio::task::LocalSet::new();
    local.block_on(&runtime, async {
        let permits = std::sync::Arc::new(Semaphore::new(MAX_CONNECTIONS));
        let mut listener = acl.create(&name, true).map_err(|e| e.to_string())?;
        if let Some(backend) = initial {
            super::executor::prewarm(backend);
        }
        loop {
            listener.connect().await.map_err(|e| e.to_string())?;
            let connected = listener;
            listener = acl.create(&name, false).map_err(|e| e.to_string())?;
            let Ok(permit) = permits.clone().try_acquire_owned() else {
                continue;
            };
            let peer_sid = sid.clone();
            // Local tasks may hold Windows handle transfer guards; never move
            // them to another runtime thread or hold them across shutdown.
            let _task = tokio::task::spawn_local(async move {
                let _permit = permit;
                if let Err(error) =
                    accept_candidate(connected, peer_sid, session, allow_persistent).await
                {
                    eprintln!("independent renderer: {error}");
                }
            });
        }
    })
}
