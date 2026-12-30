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
const DEADLINE: Duration = Duration::from_secs(5);
struct Session {
    stream: StreamId,
    pid: u32,
    backend: RendererBackend,
    live: Arc<AtomicBool>,
    events: Sender<Envelope>,
}
impl Session {
    fn current(&self) -> bool {
        self.live.load(Ordering::Acquire) && foreground_pid() == self.pid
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
struct Active {
    session: Arc<Session>,
    id: FrameId,
    reversed: bool,
    sticky: bool,
    anchor: Rect,
    work_area: Rect,
    dpi: u32,
    foreground_window: u64,
}
struct Host {
    renderer: LocalCandidateRenderer,
    panel: Box<PanelHost>,
    native_panel: Option<Box<PanelHost>>,
    interaction: InteractionState,
    backend: Option<RendererBackend>,
    active: Option<Active>,
}
fn foreground_window() -> u64 {
    #[cfg(test)]
    {
        if let Some(value) = crate::graphics::remote::model::fixture_foreground_file() {
            return value;
        }
        static FIXTURE: OnceLock<Option<u64>> = OnceLock::new();
        if let Some(value) = *FIXTURE.get_or_init(|| {
            std::env::var("WEASEL_TEST_FOREGROUND_WINDOW")
                .ok()
                .and_then(|s| s.parse().ok())
        }) {
            return value;
        }
    }
    // SAFETY: read-only OS query, numeric identity is compared, never dereferenced.
    unsafe { GetForegroundWindow() as usize as u64 }
}
fn foreground_pid() -> u32 {
    let mut pid = 0;
    // SAFETY: OS supplies a borrowed HWND, and pid is a writable scalar.
    unsafe {
        let hwnd = foreground_window() as usize as HWND;
        if !hwnd.is_null() {
            GetWindowThreadProcessId(hwnd, &mut pid);
        }
    }
    pid
}
impl Host {
    fn gpu(&self) -> Option<weasel_core::render_backend::VelloGpuBackend> {
        match self.backend {
            Some(RendererBackend::Vello(gpu)) => Some(gpu),
            _ => None,
        }
    }
    fn native_hwnd(&self) -> Option<isize> {
        self.native_panel
            .as_ref()
            .filter(|panel| panel.vulkan_glass_ready())
            .map(|panel| panel.hwnd())
    }
    fn visible_panel(&self) -> &PanelHost {
        if self.renderer.native_vulkan_presented()
            && let Some(panel) = self.native_panel.as_ref()
        {
            return panel;
        }
        &self.panel
    }
    fn show_current(&self) {
        if self.renderer.native_vulkan_presented() {
            self.panel.show(SW_HIDE);
            if let Some(panel) = self.native_panel.as_ref() {
                panel.show(SW_SHOWNA);
            }
        } else {
            if let Some(panel) = self.native_panel.as_ref() {
                panel.show(SW_HIDE);
            }
            self.panel.show(SW_SHOWNA);
        }
        self.renderer.report_standalone(self.gpu().is_some());
    }
    fn hide(&mut self) {
        self.panel.show(SW_HIDE);
        self.panel.cancel_click();
        if let Some(panel) = self.native_panel.as_ref() {
            panel.show(SW_HIDE);
            panel.cancel_click();
        }
        self.interaction.reset();
        if let Some(active) = self.active.take() {
            active.session.emit(Payload::WindowState(WindowState {
                id: Some(active.id),
                visible: false,
                reversed: false,
            }));
        }
    }
    fn reap(&mut self) {
        if self
            .active
            .as_ref()
            .is_some_and(|a| !a.session.current() || a.foreground_window != foreground_window())
        {
            self.hide();
        }
    }
    fn update(&mut self, job: Update) -> Result<(), String> {
        let id = job.snapshot.id.ok_or("no frame id")?;
        if !job.session.current()
            || job.snapshot.foreground_window == 0
            || job.snapshot.foreground_window != foreground_window()
        {
            job.session.emit(Payload::WindowState(WindowState {
                id: Some(id),
                visible: false,
                reversed: false,
            }));
            self.reap();
            return Ok(());
        }
        if self.active.as_ref().is_some_and(|a| {
            a.session.pid == job.session.pid
                && a.session.stream.connection_epoch > job.session.stream.connection_epoch
        }) {
            // A delayed packet from an older connection in this process cannot replace a newer window.
            return Ok(());
        }
        if self
            .active
            .as_ref()
            .is_some_and(|a| a.session.stream != job.session.stream)
        {
            self.hide();
        }
        let (content, status, style) = model(&job.snapshot)?;
        let anchor = checked_rect(job.snapshot.anchor)?;
        let work = checked_rect(job.snapshot.work_area)?;
        if status.disabled
            || (!status.composing
                && content.auxiliary.text.is_empty()
                && content.candidates.is_empty())
        {
            self.hide();
            job.session.emit(Payload::WindowState(WindowState {
                id: Some(id),
                visible: false,
                reversed: false,
            }));
            return Ok(());
        }
        if self.backend != Some(job.session.backend) {
            self.renderer.clear();
            match job.session.backend {
                RendererBackend::Direct2d(_) => set_vello_requested(false, "auto"),
                RendererBackend::Vello(gpu) => set_vello_requested(true, gpu.as_config()),
            }
            self.backend = Some(job.session.backend);
        }
        let pref = match job.session.backend {
            RendererBackend::Direct2d(pref) => pref,
            // Vello owns its own hardware GPU; the native composition adapter
            // can use the same WARP-first device as the legacy local host.
            _ => D2dDevicePreference::CpuFirst,
        };
        let dpi = job.snapshot.dpi as f32;
        let size = self
            .renderer
            .prepare_standalone(
                CandidateRequest {
                    hwnd: self.panel.hwnd(),
                    content,
                    status,
                    style,
                    dpi,
                    work_area: work,
                    icon_size: panel::icon_size(),
                    initial_size: Extent {
                        width: 10,
                        height: 10,
                    },
                },
                pref,
            )
            .map_err(|e| e.to_string())?;
        let frame = self.renderer.frame().ok_or("no local frame")?;
        if frame.hidden() || size.width > 8192 || size.height > 8192 {
            self.hide();
            job.session.emit(Payload::WindowState(WindowState {
                id: Some(id),
                visible: false,
                reversed: false,
            }));
            return Ok(());
        }
        // The renderer owns the visible HWND. TIP-side suppression alone
        // cannot cover a caret update queued between presentation and its
        // asynchronous acknowledgement. Retain the actual displayed anchor
        // only for tiny refinements in the same stream, monitor and DPI.
        let anchor = self.active.as_ref().map_or(anchor, |a| {
            if a.session.stream == job.session.stream
                && a.foreground_window == job.snapshot.foreground_window
                && a.work_area == work
                && a.dpi == job.snapshot.dpi
                && !frame.content().candidates.is_empty()
                && !frame.layout().show_status_icon
                && weasel_render::small_caret_refinement(a.anchor, anchor)
            {
                a.anchor
            } else {
                anchor
            }
        });
        let sticky = self.active.as_ref().is_some_and(|a| {
            a.sticky
                && a.anchor.left.abs_diff(anchor.left) < 50
                && a.anchor.top.abs_diff(anchor.top) < 50
        });
        let pos = self
            .renderer
            .position(&PanelPositionInput {
                caret: anchor,
                work_area: work,
                window: size,
                dpi_scale: dpi / 96.0,
                adjust: true,
                sticky,
                reversed: false,
            })
            .ok_or("no candidate placement")?;
        if self.interaction.publish(frame) {
            self.panel.cancel_click();
        }
        if !self.panel.resize(size.width, size.height)
            || !self.panel.place(pos.origin.x, pos.origin.y, false)
        {
            return Err("cannot position renderer HWND".into());
        }
        self.renderer.resize(size).map_err(|e| e.to_string())?;
        let gpu = self.gpu();
        let native_hwnd = self.native_panel.as_ref().and_then(|panel| {
            (panel.vulkan_glass_ready()
                && panel.resize(size.width, size.height)
                && panel.place(pos.origin.x, pos.origin.y, false))
            .then(|| panel.hwnd())
        });
        self.renderer
            .present_standalone(pos.reversed, self.interaction.feedback(), gpu, native_hwnd)
            .map_err(|e| e.to_string())?;
        // Recheck after GPU work: a closed connection or lost foreground must never reveal a stale window.
        if !job.session.current() || job.snapshot.foreground_window != foreground_window() {
            self.hide();
            return Ok(());
        }
        self.interaction
            .presented(self.renderer.frame().ok_or("no drawn frame")?, pos.reversed);
        self.active = Some(Active {
            session: job.session,
            id,
            reversed: pos.reversed,
            sticky: pos.sticky,
            anchor,
            work_area: work,
            dpi: job.snapshot.dpi,
            foreground_window: job.snapshot.foreground_window,
        });
        self.show_current();
        let a = self.active.as_ref().ok_or("no active frame")?;
        a.session.emit(Payload::WindowState(WindowState {
            id: Some(id),
            visible: true,
            reversed: a.reversed,
        }));
        Ok(())
    }
    fn event(&mut self, event: Event, hwnd: isize, wparam: usize, lparam: isize) {
        self.reap();
        if !matches!(event, Event::ClickTimer | Event::ClickReleased)
            && self.visible_panel().hwnd() != hwnd
        {
            return;
        }
        let Some(a) = self.active.as_ref() else {
            return;
        };
        let reversed = a.reversed;
        let p = PointerPoint {
            x: (lparam as u16 as i16) as i32,
            y: ((lparam >> 16) as u16 as i16) as i32,
        };
        let mut redraw = false;
        let result = match event {
            Event::MouseDown => {
                self.panel.cancel_click();
                let Some(frame) = self.renderer.frame() else {
                    return;
                };
                let e = self.interaction.press(frame.revision(), p, reversed);
                if self.interaction.has_press() {
                    self.panel.arm_click(1000);
                    redraw = true;
                }
                Some(e)
            }
            Event::MouseUp => {
                self.panel.cancel_click();
                redraw = true;
                Some(self.interaction.release(p, reversed))
            }
            Event::MouseWheel => Some(
                self.interaction
                    .scroll(((wparam >> 16) as u16 as i16) as i32, reversed),
            ),
            Event::MouseMove => {
                // No mouse capture: a release outside may not reach us.
                const MK_LBUTTON: usize = 0x0001;
                if self.interaction.has_press() && wparam & MK_LBUTTON == 0 {
                    self.interaction.cancel_press();
                    self.panel.cancel_click();
                    redraw = true;
                }
                let h = self.interaction.hover(p, reversed);
                redraw |= h.redraw;
                Some(h.event)
            }
            Event::ClickTimer => {
                self.interaction.end_press_animation();
                redraw = true;
                None
            }
            Event::ClickReleased => {
                self.interaction.cancel_press();
                redraw = true;
                None
            }
            Event::Paint | Event::Refresh => {
                redraw = true;
                None
            }
            _ => None,
        };
        if let Some(CandidateEvent { action, index, .. }) = result {
            let code = match action {
                CandidateAction::Select => 1,
                CandidateAction::Highlight => 2,
                CandidateAction::PreviousPage => 3,
                CandidateAction::NextPage => 4,
                CandidateAction::ScrollUp => 5,
                CandidateAction::ScrollDown => 6,
                _ => 0,
            };
            if code != 0 && a.session.current() {
                a.session.emit(Payload::WindowAction(WindowAction {
                    id: Some(a.id),
                    action: code,
                    index: u32::try_from(index).unwrap_or(0),
                }));
            }
        }
        let gpu = self.gpu();
        if redraw {
            let native_hwnd = self.native_hwnd();
            if self
                .renderer
                .present_standalone(reversed, self.interaction.feedback(), gpu, native_hwnd)
                .is_err()
            {
                self.hide();
            } else {
                self.show_current();
            }
        }
    }
}
struct ForegroundHook(HWINEVENTHOOK);
impl Drop for ForegroundHook {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: hook handle was acquired on this thread and is released once.
            unsafe {
                UnhookWinEvent(self.0);
            }
        }
    }
}
unsafe extern "system" fn foreground_event(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    // SAFETY: OUTOFCONTEXT is delivered on the installing thread; the message carries no pointer.
    unsafe {
        PostThreadMessageW(GetCurrentThreadId(), FOCUS, 0, 0);
    }
}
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
            let _dpi = panel::DpiScope::new();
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
            // SAFETY: registered callback is static, out-of-context, and the installing thread pumps messages.
            let hook = ForegroundHook(unsafe {
                SetWinEventHook(
                    EVENT_SYSTEM_FOREGROUND,
                    EVENT_SYSTEM_FOREGROUND,
                    std::ptr::null_mut(),
                    Some(foreground_event),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT,
                )
            });
            if hook.0.is_null() {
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
