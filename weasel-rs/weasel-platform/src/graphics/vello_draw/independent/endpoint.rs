//! Renderer-owned endpoint. The peer sends a logical request, never kernel
//! handles. Only this process creates the graphics/mapping resources.
use super::serve;
use std::{
    ffi::c_void,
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
use weasel_core::render_backend::VelloGpuBackend;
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
        INVALID_HANDLE_VALUE, LocalFree,
    },
    Security::{
        Authorization::{
            ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
            SDDL_REVISION_1,
        },
        GetTokenInformation, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
    },
    System::{
        Memory::{CreateFileMappingW, FILE_MAP_READ, PAGE_READWRITE},
        Pipes::{GetNamedPipeClientProcessId, GetNamedPipeClientSessionId},
        Threading::{
            GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_DUP_HANDLE,
            PROCESS_QUERY_LIMITED_INFORMATION,
        },
    },
};
const HANDSHAKE: Duration = Duration::from_secs(5);
const MAX_CONNECTIONS: usize = 4;

struct LocalAlloc(*mut c_void);
impl Drop for LocalAlloc {
    fn drop(&mut self) {
        // SAFETY: ownership was transferred by a successful LocalAlloc-backed API.
        unsafe { LocalFree(self.0) };
    }
}
fn user_sid(process: HANDLE) -> io::Result<String> {
    let mut token = null_mut();
    // SAFETY: the process handle is live and the token output is writable.
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: successful OpenProcessToken transfers one owned handle.
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    let mut bytes = 0u32;
    // SAFETY: null buffer and zero length query the required storage size.
    unsafe { GetTokenInformation(token.as_raw_handle(), TokenUser, null_mut(), 0, &mut bytes) };
    if bytes < size_of::<TOKEN_USER>() as u32 || bytes > 64 * 1024 {
        return Err(io::Error::last_os_error());
    }
    let mut buffer = vec![0usize; (bytes as usize).div_ceil(size_of::<usize>())];
    // SAFETY: aligned buffer has at least the required length and remains alive.
    if unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            buffer.as_mut_ptr().cast(),
            bytes,
            &mut bytes,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let mut raw = null_mut();
    // SAFETY: successful token query populated the SID within the live buffer.
    let sid = unsafe { &*buffer.as_ptr().cast::<TOKEN_USER>() }.User.Sid;
    // SAFETY: SID is owned by the token information buffer; output is writable.
    if unsafe { ConvertSidToStringSidW(sid, &mut raw) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let _guard = LocalAlloc(raw.cast());
    // SAFETY: the API returns a null-terminated UTF-16 SID for the live allocation.
    unsafe { windows::core::PWSTR(raw).to_string() }.map_err(|_| io::ErrorKind::InvalidData.into())
}
fn current_sid() -> io::Result<String> {
    // SAFETY: GetCurrentProcess returns the live current-process pseudo-handle.
    user_sid(unsafe { GetCurrentProcess() })
}
pub fn endpoint_name() -> io::Result<String> {
    Ok(format!(
        r"\\.\pipe\rabbit-render-v1-{}-{}",
        current_sid()?,
        crate::process::session_id()?
    ))
}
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
        Ok(TransportKind::Dx12Surface) => {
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
async fn accept_candidate(pipe: NamedPipeServer, sid: String, session: u32) -> Result<(), String> {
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
    let backend = match GpuApi::try_from(connect.gpu).map_err(|_| "invalid GPU API")? {
        GpuApi::Auto => VelloGpuBackend::Auto,
        GpuApi::Dx12 => VelloGpuBackend::Dx12,
        GpuApi::Vulkan => VelloGpuBackend::Vulkan,
    };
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
        let read_access = if kind == TransportKind::Dx12Surface {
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
    let _sta = crate::process::Sta::new().map_err(|e| format!("endpoint COM STA: {e:#x}"))?;
    let name = endpoint_name().map_err(|e| e.to_string())?;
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
                if let Err(error) = accept_candidate(connected, peer_sid, session).await {
                    eprintln!("independent renderer: {error}");
                }
            });
        }
    })
}
