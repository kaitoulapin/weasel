#![forbid(unsafe_code)]
//! The native desktop owns windows only. A thread-affine Rust actor owns all
//! Rime state, and pipe workers exchange owned requests and replies with it.
use super::*;
use crate::{
    dispatch::{Dispatcher, Invocation, Operation, Outcome},
    runtime::{
        Runtime,
        actor::{Actor, ActorHandle},
    },
    service_window::{Effects, ServiceHost},
    startup::windows::InstanceGuard,
};
use std::{
    cell::{Cell, RefCell},
    num::NonZeroU32,
    rc::Rc,
    sync::Arc,
};
use weasel_core::{NativeMessage, candidate::layout::Rect, native_text};
use weasel_engine::{
    EngineProfile, Frontend, KeyEvent, PageDirection, ServiceState, SessionCommand,
    SessionPresence, UiEffect,
};
use weasel_ipc::{
    Command as WireCommand, ReplyHeader,
    server::{self, ReplyWriter},
};
use weasel_platform::{
    notice::{NoticeModel, NoticeWindow},
    process::NamedMutex,
    system::theme::Palette,
};

const NOTIFY: u32 = 0x8012 + 200;
const CLASS: &str = "WeaselIPCWindow_1.0";

enum Work {
    Effect(UiEffect),
    Move(Rect),
}
struct Bus {
    target: TrayTarget,
    mailbox: Arc<TrayMailbox>,
    pending: Mutex<VecDeque<Work>>,
}
impl Bus {
    fn push(&self, work: Work) {
        let mut queue = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        // Coalesce caret movement and hidden-model refreshes. A notice/show
        // or explicit hide retains its ordering relative to other events.
        match &work {
            Work::Move(_) => queue.retain(|w| !matches!(w, Work::Move(_))),
            Work::Effect(UiEffect::Frame { show_ms: None, .. }) => {
                if matches!(
                    queue.back(),
                    Some(Work::Effect(UiEffect::Frame { show_ms: None, .. }))
                ) {
                    queue.pop_back();
                }
            }
            Work::Effect(UiEffect::Hide) => {
                queue.retain(|w| {
                    !matches!(
                        w,
                        Work::Effect(UiEffect::Hide | UiEffect::Frame { show_ms: None, .. })
                    )
                });
            }
            _ => {}
        }
        let wake = queue.is_empty();
        queue.push_back(work);
        if wake {
            self.target.wake();
        }
    }
    fn effects(&self, effects: Vec<UiEffect>) {
        for effect in effects {
            match effect {
                UiEffect::Tray {
                    visible,
                    disabled,
                    ascii,
                    chinese_icon,
                    ascii_icon,
                    delayed,
                } => self.mailbox.submit(
                    visible,
                    disabled,
                    ascii,
                    &chinese_icon,
                    &ascii_icon,
                    delayed,
                ),
                other => self.push(Work::Effect(other)),
            }
        }
    }
    fn drain(&self, desktop: &Desktop, notice: &NoticeWindow) {
        let work = std::mem::take(&mut *self.pending.lock().unwrap_or_else(|e| e.into_inner()));
        for item in work {
            match item {
                Work::Move(rect) => notice.move_to(rect),
                Work::Effect(UiEffect::Hide) => notice.hide(),
                Work::Effect(UiEffect::Preferences(prefs)) => {
                    weasel_platform::graphics::set_vello_requested(prefs.vello, &prefs.gpu);
                    desktop.renderer_preferences(prefs.mode, prefs.priority);
                }
                Work::Effect(UiEffect::Frame { frame, show_ms }) => {
                    notice.update(NoticeModel {
                        style: frame.style,
                        status: frame.status,
                        content: frame.content,
                        mode: frame.mode,
                    });
                    if let Some(ms) = show_ms {
                        notice.show_with_timeout(ms);
                    }
                }
                Work::Effect(UiEffect::Tray { .. }) => {
                    unreachable!("tray updates use their own mailbox")
                }
            }
        }
    }
}
fn blocked() -> bool {
    NamedMutex::exists(&"WeaselDeployerMutex".encode_utf16().collect::<Vec<_>>()).unwrap_or(true)
}
fn dark() -> bool {
    CurrentUserKey::new(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
        .and_then(|key| key.read_dword("AppsUseLightTheme"))
        .ok()
        .flatten()
        == Some(0)
}

#[derive(Clone)]
struct Control(Rc<ControlState>);
struct ControlState {
    runtime: Rc<Runtime>,
    hwnd: Cell<isize>,
    palette: Cell<Palette>,
    actor: RefCell<Option<ActorHandle<Frontend>>>,
    bus: RefCell<Option<Arc<Bus>>>,
    commands: RefCell<Option<Arc<Commands>>>,
}
impl Effects for Control {
    fn created(&self, hwnd: isize, palette: Palette) -> bool {
        self.0.hwnd.set(hwnd);
        self.0.palette.set(palette);
        true
    }
    fn destroyed(&self) {}
    fn closed(&self) {
        self.0.hwnd.set(0);
    }
    fn end_session(&self) {
        let _ = self.0.runtime.stop();
        if let Some(actor) = self.0.actor.borrow().as_ref() {
            let _ = actor.call(Frontend::stop);
        }
    }
    fn try_effect<T>(&self, run: impl FnOnce() -> T) -> Option<T> {
        self.0.runtime.dispatcher().try_run(run)
    }
    fn refresh_theme(&self, palette: Palette) -> bool {
        self.0.palette.set(palette);
        if let (Some(actor), Some(bus)) =
            (self.0.actor.borrow().as_ref(), self.0.bus.borrow().clone())
        {
            let dark = dark();
            return !actor
                .try_post(move |frontend| {
                    frontend.theme(palette, dark);
                    bus.effects(frontend.drain_effects());
                })
                .is_err_and(|error| error.kind() == io::ErrorKind::WouldBlock);
        }
        true
    }
    fn command(&self, wparam: usize, lparam: isize) -> bool {
        let id = (wparam & 0xffff) as u16;
        if matches!(u32::from(id), menu::ENABLE_ASCII | menu::DISABLE_ASCII) {
            if let (Some(actor), Some(bus)) =
                (self.0.actor.borrow().as_ref(), self.0.bus.borrow().clone())
            {
                let enabled = u32::from(id) == menu::ENABLE_ASCII;
                let session = lparam as u32;
                return actor
                    .try_post(move |frontend| {
                        frontend
                            .command(session, SessionCommand::SetOption(c"ascii_mode", enabled));
                        bus.effects(frontend.drain_effects());
                    })
                    .is_ok();
            }
            return true;
        }
        self.0
            .commands
            .borrow()
            .as_ref()
            .is_some_and(|commands| commands.enqueue(id))
    }
    fn refresh_tray(&self) {
        if let Some(bus) = self.0.bus.borrow().as_ref() {
            bus.mailbox.mark_ready();
        }
    }
}

#[derive(Clone)]
struct PipeHost {
    presence: SessionPresence,
    #[cfg(feature = "tsf-diagnostics")]
    trace: Arc<weasel_platform::ipc_diagnostics::IpcTrace>,
    actor: ActorHandle<Frontend>,
    bus: Arc<Bus>,
    commands: Arc<Commands>,
}
struct Rollback {
    id: NonZeroU32,
    previous: u32,
}
struct Reply {
    value: u32,
    response: Option<weasel_engine::EncodedResponse>,
    rollback: Option<Rollback>,
    suspended: Option<bool>,
}
impl Reply {
    fn value(value: u32) -> Self {
        Self {
            value,
            response: None,
            rollback: None,
            suspended: None,
        }
    }
}

fn app_name(body: &[u8]) -> std::ffi::CString {
    let units: Vec<_> = body
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .take(2048)
        .map(u16::from_le_bytes)
        .collect();
    let Some(range) = weasel_engine::client_app_span(&units) else {
        return std::ffi::CString::default();
    };
    weasel_platform::desktop::normalize_client_app(&units[range])
}

impl PipeHost {
    fn invoke(
        &self,
        dispatcher: &Dispatcher,
        request: Invocation,
        body: &[u8],
        writer: &mut ReplyWriter<'_>,
        received: std::time::Instant,
    ) -> io::Result<Outcome<Rollback>> {
        use Operation as Op;
        let budget = if request.operation == Op::StartSession {
            Some(std::time::Duration::from_secs(3))
        } else if matches!(
            request.operation,
            Op::ProcessKey
                | Op::CommitComposition
                | Op::ClearComposition
                | Op::SelectCandidate
                | Op::HighlightCandidate
                | Op::ChangePage
                | Op::FocusIn
                | Op::FocusOut
                | Op::InputPosition
        ) {
            Some(std::time::Duration::from_millis(500))
        } else {
            None
        };
        let peer = budget.map(|_| writer.peer_probe());
        if peer.as_ref().is_some_and(|peer| !peer.connected()) {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        if request.operation == Op::StartMaintenance {
            dispatcher.set_suspended(true);
        }
        let _maintenance = (request.operation == Op::StartSession
            && self
                .actor
                .call(|frontend| frontend.state() != ServiceState::Ready)?)
        .then(|| dispatcher.maintenance());
        let bus = self.bus.clone();
        let commands = self.commands.clone();
        let app = (request.operation == Op::StartSession).then(|| app_name(body));
        #[cfg(feature = "tsf-diagnostics")]
        let (queued, trace) = (std::time::Instant::now(), self.trace.clone());
        let result = self.actor.call(move |frontend| {
            #[cfg(feature = "tsf-diagnostics")]
            let started = std::time::Instant::now();
            // The actor may have queued behind theme work even after passing
            // the gate. An abandoned request must not mutate Rime.
            if budget.is_some_and(|limit| received.elapsed() >= limit)
                || peer.as_ref().is_some_and(|peer| !peer.connected())
            {
                #[cfg(feature = "tsf-diagnostics")]
                trace.event(format_args!(
                    "IpcExpired command={} session={} elapsed_us={}",
                    request.command_id,
                    request.session_id,
                    received.elapsed().as_micros()
                ));
                return Err(io::Error::from(io::ErrorKind::TimedOut));
            }
            let reply = Self::dispatch(frontend, &bus, &commands, request, app);
            bus.effects(frontend.drain_effects());
            #[cfg(feature = "tsf-diagnostics")]
            trace.event(format_args!(
                "IpcActor command={} session={} actor_queue_us={} execute_us={}",
                request.command_id,
                request.session_id,
                started.duration_since(queued).as_micros(),
                started.elapsed().as_micros()
            ));
            Ok(reply)
        })??;
        if let Some(suspended) = result.suspended {
            dispatcher.set_suspended(suspended);
        }
        if let Some(response) = result.response {
            writer.append(&response.header[..response.header_len]);
            writer.append(&response.body);
        }
        Ok(match result.rollback {
            Some(rollback) => Outcome::with_rollback(result.value, rollback),
            None => Outcome::value(result.value),
        })
    }
    fn dispatch(
        frontend: &mut Frontend,
        bus: &Bus,
        commands: &Commands,
        request: Invocation,
        app: Option<std::ffi::CString>,
    ) -> Reply {
        use Operation as Op;
        let op = request.operation;
        match op {
            Op::StartMaintenance => {
                frontend.stop();
                return Reply::value(0);
            }
            Op::EndMaintenance => {
                if frontend.state() != ServiceState::Ready {
                    frontend.initialize(blocked(), dark(), true);
                }
                frontend.close_sessions();
                return Reply {
                    suspended: Some(frontend.state() != ServiceState::Ready),
                    ..Reply::value(0)
                };
            }
            Op::StartSession => {
                let mut suspended = None;
                if frontend.state() != ServiceState::Ready {
                    frontend.initialize(blocked(), dark(), true);
                    frontend.close_sessions();
                    suspended = Some(frontend.state() != ServiceState::Ready);
                }
                if frontend.state() != ServiceState::Ready {
                    return Reply {
                        suspended,
                        ..Reply::value(0)
                    };
                }
                return match frontend.create_session(app.as_deref().unwrap_or(c"")) {
                    Some((id, previous, response)) => Reply {
                        value: id.get(),
                        response,
                        rollback: Some(Rollback { id, previous }),
                        suspended,
                    },
                    None => Reply {
                        suspended,
                        ..Reply::value(0)
                    },
                };
            }
            Op::ReloadFrontendConfig => {
                return Reply::value(u32::from(frontend.reload_frontend_config()));
            }
            Op::ReloadRenderPreferences => {
                return Reply::value(u32::from(
                    frontend.reload_render_preferences(request.parameter),
                ));
            }
            Op::EndSession | Op::FocusOut => bus.push(Work::Effect(UiEffect::Hide)),
            Op::InputPosition => bus.push(Work::Move(
                weasel_platform::panel::physical_to_logical_position(Rect {
                    left: request.position.left,
                    top: request.position.top,
                    right: request.position.right,
                    bottom: request.position.bottom,
                }),
            )),
            _ => {}
        }
        let command = match op {
            Op::FindSession => SessionCommand::Find,
            Op::EndSession => SessionCommand::Remove,
            Op::ProcessKey => SessionCommand::Key(KeyEvent {
                code: request.keycode,
                modifiers: request.modifiers,
            }),
            Op::CommitComposition => SessionCommand::Commit,
            Op::ClearComposition => SessionCommand::Clear,
            Op::SelectCandidate => SessionCommand::Select(request.parameter as usize),
            Op::HighlightCandidate => SessionCommand::Highlight(request.parameter as usize),
            Op::ChangePage => SessionCommand::Page(if request.parameter != 0 {
                PageDirection::Previous
            } else {
                PageDirection::Next
            }),
            Op::FocusIn => SessionCommand::FocusIn,
            Op::FocusOut => SessionCommand::FocusOut,
            Op::InputPosition => SessionCommand::Position,
            Op::TrayCommand => match request.parameter & 0xffff {
                menu::ENABLE_ASCII => SessionCommand::SetOption(c"ascii_mode", true),
                menu::DISABLE_ASCII => SessionCommand::SetOption(c"ascii_mode", false),
                id => {
                    return Reply::value(u32::from(
                        id != Command::ShowMenu as u32 && commands.enqueue(id as u16),
                    ));
                }
            },
            _ => return Reply::value(0),
        };
        let (handled, response) = frontend.command(request.session_id, command);
        let value = match op {
            Op::FindSession => {
                if handled {
                    request.session_id
                } else {
                    0
                }
            }
            Op::TrayCommand => 1,
            _ => u32::from(handled),
        };
        Reply {
            value,
            response,
            ..Reply::value(0)
        }
    }
    fn listen(
        &self,
        dispatcher: &Dispatcher,
        name: &[u16],
        stop: &server::Cancellation,
    ) -> io::Result<()> {
        server::listen(name, true, stop, |frame, reply| {
            let received = std::time::Instant::now();
            // Wake and send the reply promptly after the prioritized engine
            // finishes. Do not boost maintenance, shutdown or idle workers,
            // and never change the client application's thread priority.
            let _input_priority = matches!(
                frame.header.command(),
                Some(
                    WireCommand::Echo
                        | WireCommand::StartSession
                        | WireCommand::EndSession
                        | WireCommand::ProcessKeyEvent
                        | WireCommand::FocusIn
                        | WireCommand::FocusOut
                        | WireCommand::UpdateInputPosition
                        | WireCommand::CommitComposition
                        | WireCommand::ClearComposition
                        | WireCommand::SelectCandidate
                        | WireCommand::HighlightCandidate
                        | WireCommand::ChangePage
                )
            )
            .then(|| weasel_platform::process::InputPriorityGuard::acquire().ok())
            .flatten();
            // Echo is a liveness check, not an engine operation. Keep it out
            // of the gate and actor, especially while a cold session loads.
            if frame.header.command() == Some(WireCommand::Echo) {
                let id = frame.header.session_id;
                let result = reply.send(ReplyHeader(
                    dispatcher.probe_session(id, self.presence.contains(id)),
                ));
                #[cfg(feature = "tsf-diagnostics")]
                self.trace.event(format_args!(
                    "IpcProbe session={id} total_us={} sent={}",
                    received.elapsed().as_micros(),
                    result.is_ok()
                ));
                return result;
            }
            dispatcher.handle(
                frame.header,
                reply,
                || stop.requested(),
                |invocation, writer| {
                    #[cfg(feature = "tsf-diagnostics")]
                    self.trace.event(format_args!(
                        "IpcGate command={} session={} gate_us={}",
                        invocation.command_id,
                        invocation.session_id,
                        received.elapsed().as_micros()
                    ));
                    self.invoke(
                        dispatcher,
                        invocation,
                        frame.body.as_bytes(),
                        writer,
                        received,
                    )
                },
                |ack, rollback, writer| {
                    #[cfg(feature = "tsf-diagnostics")]
                    self.trace.event(format_args!(
                        "IpcReplyReady command={} session={} total_us={}",
                        frame.header.command_id,
                        frame.header.session_id,
                        received.elapsed().as_micros()
                    ));
                    let result = writer.send(ReplyHeader(ack));
                    #[cfg(feature = "tsf-diagnostics")]
                    self.trace.event(format_args!(
                        "IpcReply command={} session={} total_us={} sent={}",
                        frame.header.command_id,
                        frame.header.session_id,
                        received.elapsed().as_micros(),
                        result.is_ok()
                    ));
                    if result.is_err()
                        && let Some(rollback) = rollback
                    {
                        dispatcher.run_locked(|| {
                            let _ = self.actor.call(move |frontend| {
                                frontend.rollback_session(rollback.id, rollback.previous)
                            });
                        });
                    }
                    result
                },
                || {
                    self.bus.target.quit();
                },
            )
        })
    }
}

pub(super) fn run_desktop(check_updates: bool) -> Result<i32, Box<dyn std::error::Error>> {
    let _instance = InstanceGuard::current_user()?;
    desktop::register_restart();
    let runtime = Rc::new(Runtime::default());
    let control = Control(Rc::new(ControlState {
        runtime: runtime.clone(),
        hwnd: Cell::new(0),
        palette: Cell::new([0; 9]),
        actor: RefCell::new(None),
        bus: RefCell::new(None),
        commands: RefCell::new(None),
    }));
    let _window = ServiceHost::create(
        CLASS,
        NOTIFY,
        [menu::ENABLE_ASCII, menu::DISABLE_ASCII],
        control.clone(),
    )?;
    let hwnd = control.0.hwnd.get();
    let target = TrayTarget::new(hwnd);
    let mailbox = Arc::new(TrayMailbox::default());
    mailbox.bind(hwnd, NOTIFY);
    let commands = Arc::new(Commands {
        target,
        queue: Mutex::default(),
    });
    let bus = Arc::new(Bus {
        target,
        mailbox: mailbox.clone(),
        pending: Mutex::default(),
    });
    *control.0.bus.borrow_mut() = Some(bus.clone());
    *control.0.commands.borrow_mut() = Some(commands.clone());
    let root = desktop::program_dir()?;
    let path = |path: &Path| {
        path.to_str()
            .map(str::to_owned)
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))
    };
    let profile = EngineProfile {
        shared: path(&root.join("data"))?,
        user: path(&desktop::user_dir()?)?,
        log: path(&desktop::log_dir()?)?,
        distribution_name: weasel_platform::desktop::ime_display_name().into(),
        distribution_code: "Weasel".into(),
        version: env!("CARGO_PKG_VERSION").into(),
    };
    let language = menu::language();
    let notices = [
        NativeMessage::DeployStart,
        NativeMessage::DeploySuccess,
        NativeMessage::DeployFailure,
    ]
    .map(|message| {
        native_text(language, message)
            .iter()
            .copied()
            .take_while(|&u| u != 0)
            .collect()
    });
    let palette = control.0.palette.get();
    let frontend_bus = bus.clone();
    let actor = Actor::spawn("weasel-engine", move || {
        if let Err(error) = weasel_platform::process::prioritize_current_input_thread() {
            log(&format!("input worker priority: {error}"));
        }
        let mut frontend = Frontend::prepare(profile, std::process::id(), palette, notices)
            .map_err(io::Error::other)?;
        frontend.initialize(blocked(), dark(), false);
        frontend_bus.effects(frontend.drain_effects());
        Ok(frontend)
    })?;
    let handle = actor.handle();
    let presence = handle.call(|frontend| frontend.state.registry.presence())?;
    *control.0.actor.borrow_mut() = Some(handle.clone());
    #[cfg(feature = "independent-rendering")]
    let prefs = handle.call(|frontend| frontend.preferences().clone())?;
    let notice = NoticeWindow::new(hwnd)?;
    let channel = UpdateChannel::startup(check_updates, selected_channel());
    let updates = initialize_updates(&root, channel, target);
    #[cfg(feature = "independent-rendering")]
    let independent_renderer = weasel_platform::process::RendererProcess::start(
        &root,
        prefs.mode,
        weasel_core::render_backend::RendererPriority::from_code(prefs.priority),
        log,
    )
    .map_err(|error| log(&format!("independent renderer startup: {error}")))
    .ok();
    // Initial tray snapshot is queued prior to creation; the real snapshot
    // will determine whether the shell registration is visible.
    let tray = match TrayUi::new(hwnd, false) {
        Ok(tray) => Some(tray),
        Err(error) => {
            log(&format!("tray initialization: {error}"));
            None
        }
    };
    let desktop = Desktop {
        mailbox,
        commands,
        tray,
        updates,
        update_feedback: Cell::new(UpdateFeedback::default()),
        root,
        #[cfg(feature = "independent-rendering")]
        independent_renderer,
    };
    if check_updates && let Err(error) = desktop.check_updates() {
        log(&format!("manual update check: {error}"));
    }
    let name = weasel_ipc::client::current_user_pipe_name()?;
    let pipe = PipeHost {
        presence,
        #[cfg(feature = "tsf-diagnostics")]
        trace: Arc::new(weasel_platform::ipc_diagnostics::IpcTrace::new()),
        actor: handle,
        bus: bus.clone(),
        commands: desktop.commands.clone(),
    };
    runtime.start(move |dispatcher, stop| {
        if let Err(error) = pipe.listen(dispatcher, &name, stop) {
            log(&format!("IPC listener: {error}"));
            pipe.bus.target.quit();
        }
    })?;
    let result = desktop.message_loop_with(|| bus.drain(&desktop, &notice));
    runtime.stop()?;
    desktop.mailbox.disable();
    *control.0.actor.borrow_mut() = None;
    drop(actor);
    Ok(result)
}
