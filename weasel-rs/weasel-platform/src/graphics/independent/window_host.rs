//! One renderer-owned candidate HWND and one graphics owner, on a dedicated STA.
//! The authenticated IPC task sends owned value snapshots. No surface handles
//! or pixel buffers cross the renderer-window protocol.
use super::RendererBackend;
use crate::{
    graphics::{
        local::{CandidateRequest, LocalCandidateRenderer},
        remote::model::{checked_rect, model},
        set_vello_requested,
    },
    panel::{self, PanelHost, bridge::Event},
    process::Sta,
};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    sync::mpsc::{self as async_mpsc, Sender},
};
use weasel_core::{
    candidate::{
        frame::{CandidateAction, CandidateEvent, InteractionState, PointerPoint},
        layout::{Extent, Rect},
        position::PanelPositionInput,
    },
    render_backend::D2dDevicePreference,
};
use weasel_ipc::render::{
    transport::{Reader, Writer},
    wire::{Envelope, FrameId, Payload, RenderSnapshot, StreamId, WindowAction, WindowState},
};
use windows_sys::Win32::{
    Foundation::HWND,
    System::Threading::GetCurrentThreadId,
    UI::{
        Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
        WindowsAndMessaging::*,
    },
};

const WAKE: u32 = WM_APP + 20;
const FOCUS: u32 = WM_APP + 21;
const POPUP: u32 = WM_APP + 22;
const DEADLINE: Duration = Duration::from_secs(5);
struct Session {
    stream: StreamId,
    pid: u32,
    backend: RendererBackend,
    live: Arc<AtomicBool>,
    events: Sender<Envelope>,
}
impl Session {
    fn current_target(&self, root: u64) -> Option<FocusTarget> {
        if !self.live.load(Ordering::Acquire) {
            return None;
        }
        focus_target().filter(|target| target.accepts(root, self.pid))
    }
    fn emit(&self, payload: Payload) {
        if self.events.try_send(Envelope::new(payload)).is_err() {
            self.live.store(false, Ordering::Release);
        }
    }
}
struct Update {
    session: Arc<Session>,
    snapshot: RenderSnapshot,
}
enum Command {
    Update(Box<Update>),
    Hide(StreamId),
}
#[derive(Clone)]
struct Link {
    tx: mpsc::SyncSender<Command>,
    tid: u32,
}
impl Link {
    fn wake(&self) -> Result<(), String> {
        // SAFETY: thread ID was obtained after creation of its message queue; only value messages are posted.
        if unsafe { PostThreadMessageW(self.tid, WAKE, 0, 0) } == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(())
    }
    fn send(&self, cmd: Command) -> Result<(), String> {
        self.tx
            .try_send(cmd)
            .map_err(|_| "renderer window queue unavailable".to_string())?;
        self.wake()
    }
}
struct Connection {
    link: Link,
    session: Arc<Session>,
}
impl Drop for Connection {
    fn drop(&mut self) {
        self.session.live.store(false, Ordering::Release);
        let _ = self.link.send(Command::Hide(self.session.stream));
        // Even a full command queue cannot prevent the worker from reaping a dead stream.
        let _ = self.link.wake();
    }
}
mod host;
use host::Host;

mod foreground;
use foreground::{FocusTarget, ForegroundHook, focus_target, foreground_event};
static HOST: OnceLock<Option<Link>> = OnceLock::new();
fn start(initial: Option<RendererBackend>) -> Option<Link> {
    let (tx, rx) = mpsc::sync_channel::<Command>(16);
    let (ready, started) = mpsc::sync_channel(1);
    thread::Builder::new()
        .name("rabbit-window-host".into())
        .spawn(move || {
            let Ok(_sta) = Sta::new() else {
                return;
            };
            // Keep the HWND owner per-monitor-aware for placement, input and rendering.
            let _dpi = crate::window::dpi::DpiScope::new();
            let mut msg = MSG::default();
            // SAFETY: create the Win32 message queue before publishing its thread ID.
            unsafe {
                PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
            }
            let state = Rc::new(RefCell::new(Host {
                panel: panel::new_panel_host(),
                native_panel: None,
                renderer: Default::default(),
                interaction: Default::default(),
                backend: None,
                active: None,
                last_cursor: None,
                popup_watch: None,
            }));
            let weak = Rc::downgrade(&state);
            let dispatch: Rc<dyn Fn(Event, isize, usize, isize)> =
                Rc::new(move |event, hwnd, w, l| {
                    if let Some(host) = weak.upgrade()
                        && let Ok(mut host) = host.try_borrow_mut()
                    {
                        host.event(event, hwnd, w, l);
                    }
                });
            if !state
                .borrow()
                .panel
                .create_with_handler(0, false, dispatch.clone())
            {
                return;
            }
            // The compatibility panel remains hidden on the native path.
            // Only backends that could select Vulkan need a second HWND.
            if !(cfg!(test)
                && std::env::var_os("WEASEL_RENDER_TEST_DISABLE_VULKAN_NATIVE").is_some())
                && initial.is_none_or(|backend| {
                    matches!(
                        backend,
                        RendererBackend::Vello(
                            weasel_core::render_backend::VelloGpuBackend::Auto
                                | weasel_core::render_backend::VelloGpuBackend::Vulkan
                        )
                    )
                })
            {
                let native = panel::new_panel_host();
                if native.create_vulkan_with_handler(dispatch) {
                    state.borrow_mut().native_panel = Some(native);
                }
            }
            // Focus can move between children of the same foreground frame
            // without a SYSTEM_FOREGROUND event. Register both exact events.
            let hooks = [EVENT_SYSTEM_FOREGROUND, EVENT_OBJECT_FOCUS].map(|event| {
                // SAFETY: callback is static, out-of-context, and this thread pumps messages.
                ForegroundHook(unsafe {
                    SetWinEventHook(
                        event,
                        event,
                        std::ptr::null_mut(),
                        Some(foreground_event),
                        0,
                        0,
                        WINEVENT_OUTOFCONTEXT,
                    )
                })
            });
            if hooks.iter().any(|hook| hook.0.is_null()) {
                return;
            }
            // SAFETY: current thread ID is valid and its message queue exists.
            let _ = ready.send(unsafe { GetCurrentThreadId() });
            if let Some(backend) = initial {
                let mut host = state.borrow_mut();
                let (pref, gpu) = match backend {
                    RendererBackend::Direct2d(pref) => (pref, None),
                    RendererBackend::Vello(gpu) => (D2dDevicePreference::CpuFirst, Some(gpu)),
                };
                match host.renderer.prewarm_standalone(pref, gpu) {
                    Ok(()) => {
                        host.backend = Some(backend);
                        set_vello_requested(
                            gpu.is_some(),
                            gpu.map_or("auto", |api| api.as_config()),
                        );
                        eprintln!("renderer window prewarmed: {backend:?}");
                    }
                    Err(error) => {
                        host.renderer.clear();
                        eprintln!("renderer window prewarm failed: {error}");
                    }
                }
            }
            loop {
                // SAFETY: message queue is owned by this thread; the stack MSG is valid.
                if unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) } <= 0 {
                    break;
                }
                if msg.message == WAKE && msg.hwnd.is_null() {
                    while let Ok(cmd) = rx.try_recv() {
                        let mut host = state.borrow_mut();
                        host.reap();
                        match cmd {
                            Command::Hide(stream) => {
                                if host
                                    .active
                                    .as_ref()
                                    .is_some_and(|a| a.session.stream == stream)
                                {
                                    host.hide();
                                }
                            }
                            Command::Update(job) => {
                                let session = job.session.clone();
                                if let Err(error) = host.update(*job) {
                                    host.hide();
                                    session.live.store(false, Ordering::Release);
                                    eprintln!("candidate window: {error}");
                                }
                            }
                        }
                    }
                    state.borrow_mut().reap();
                } else if msg.message == POPUP && msg.hwnd.is_null() {
                    foreground::clear_popup_pending();
                    state.borrow_mut().restore_popup_order();
                } else if msg.message == FOCUS && msg.hwnd.is_null() {
                    state.borrow_mut().reap();
                } else {
                    // SAFETY: Win32 populated MSG; handlers run on this STA.
                    unsafe {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
            }
        })
        .ok()?;
    Some(Link {
        tx,
        tid: started.recv_timeout(DEADLINE).ok()?,
    })
}
pub(super) fn prewarm(backend: RendererBackend) {
    let _ = HOST.get_or_init(|| start(Some(backend)));
}
pub(super) async fn serve<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
    mut reader: Reader<R>,
    mut writer: Writer<W>,
    stream: StreamId,
    backend: RendererBackend,
    pid: u32,
) -> Result<(), String> {
    let link = HOST
        .get_or_init(|| start(None))
        .as_ref()
        .ok_or("renderer window host unavailable")?
        .clone();
    let (events, mut incoming) = async_mpsc::channel(32);
    let conn = Connection {
        link,
        session: Arc::new(Session {
            stream,
            pid,
            backend,
            live: Arc::new(AtomicBool::new(true)),
            events,
        }),
    };
    writer
        .send(&Envelope::new(Payload::WindowReady(stream)), DEADLINE)
        .await
        .map_err(|e| format!("{e:?}"))?;
    let read = async {
        let mut revision = 0;
        loop {
            match reader
                .receive(Duration::from_secs(300))
                .await
                .map_err(|e| format!("{e:?}"))?
                .payload
            {
                Some(Payload::Snapshot(snapshot)) => {
                    let id = snapshot.id.ok_or("no frame id")?;
                    if id.stream != Some(stream) || id.revision <= revision {
                        return Err("stale renderer-window snapshot".into());
                    }
                    revision = id.revision;
                    if !conn.session.live.load(Ordering::Acquire) {
                        return Err("renderer-window session closed".into());
                    }
                    conn.link.send(Command::Update(Box::new(Update {
                        session: conn.session.clone(),
                        snapshot: *snapshot,
                    })))?;
                }
                Some(Payload::Close(id)) if id == stream => return Ok(()),
                _ => return Err("invalid renderer-window request".into()),
            }
        }
    };
    let write = async {
        while let Some(message) = incoming.recv().await {
            writer
                .send(&message, DEADLINE)
                .await
                .map_err(|e| format!("{e:?}"))?;
        }
        Ok(())
    };
    tokio::select! {result=read=>result,result=write=>result}
}
