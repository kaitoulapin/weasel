//! Connection identity, pipe establishment and callback ownership.
use super::*;

pub(super) fn expected_renderer() -> io::Result<std::path::PathBuf> {
    use crate::registry::{RegistryView, registered_root};
    let base = registered_root(RegistryView::X86)?
        .or(registered_root(RegistryView::X64)?)
        .ok_or(io::ErrorKind::NotFound)?;
    base.join("weasel-renderer.exe").canonicalize()
}
pub(super) fn authenticate(
    pipe: &NamedPipeClient,
    expected: &Path,
) -> io::Result<(OwnedHandle, bool)> {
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

pub(super) struct Connection {
    pub(super) stream: StreamId,
    pub(super) byte_capacity: u64,
    pub(super) extent: Option<SurfaceExtent>,
    pub(super) requests: watch::Sender<Option<RenderSnapshot>>,
    pub(super) presented: watch::Sender<Option<PresentationReport>>,
    pub(super) result: FrameSlot,
    pub(super) external_mailbox: Arc<Mutex<external::Mailbox>>,
    pub(super) failed: Arc<AtomicBool>,
    pub(super) renderer_exited: Arc<AtomicBool>,
}
impl Connection {
    pub(super) fn start(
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
/// A hot enable or supervised restart may publish a new frame before the
/// renderer binds its pipe. Keep the latest frame pending on the existing
/// background connection worker rather than treating that race as a surface
/// failure. Genuine connection/identity failures retain the recovery policy.
pub(super) async fn open_renderer_pipe(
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

pub(super) fn renderer_has_exited(peer: &OwnedHandle) -> bool {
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
