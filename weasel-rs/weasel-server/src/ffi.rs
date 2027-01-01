//! Native presentation boundary. Rust owns the
//! dispatch gate, protocol interpretation, acknowledgement and shutdown.
//! C++ callbacks only perform native/engine effects and append reply text.

#[cfg(feature = "native-engine")]
mod engine;
mod runtime;
mod startup;
mod window;

use std::ffi::{c_char, c_int, c_void};
use std::io;

#[cfg(not(feature = "native-engine"))]
use weasel_ipc::ReplyHeader;
use weasel_ipc::server::{self, Cancellation, ReplyWriter};

#[cfg(feature = "native-engine")]
use crate::dispatch::Operation;
use crate::dispatch::{Dispatcher, InputPosition, Invocation, Outcome};
#[cfg(feature = "native-engine")]
use engine::SessionRollback;
#[cfg(not(feature = "native-engine"))]
type SessionRollback = ();

#[repr(C)]
struct NativeRequest {
    command_id: u32,
    parameter: u32,
    session_id: u32,
    keycode: u16,
    modifiers: u16,
    position: InputPosition,
    body: *const u8,
    body_len: usize,
    reply: *mut c_void,
}

impl NativeRequest {
    fn new(invocation: Invocation, body: &[u8], reply: &mut ReplyWriter<'_>) -> Self {
        Self {
            command_id: invocation.command_id,
            parameter: invocation.parameter,
            session_id: invocation.session_id,
            keycode: invocation.keycode,
            modifiers: invocation.modifiers,
            position: invocation.position,
            body: body.as_ptr(),
            body_len: body.len(),
            reply: std::ptr::from_mut(reply).cast(),
        }
    }
}

type NativeCall = unsafe extern "C" fn(*mut c_void, *const NativeRequest, *mut u32) -> c_int;
type NativeEffect = unsafe extern "C" fn(*mut c_void) -> c_int;
type NativeFailure = unsafe extern "C" fn(*mut c_void, u32);
type SessionEffects =
    unsafe extern "C" fn(*mut c_void, *const NativeRequest, u32, u32, c_int) -> c_int;

type PrepareSession = unsafe extern "C" fn(*mut c_void, u32, *mut c_int) -> c_int;
type NormalizeApp =
    unsafe extern "C" fn(*mut c_void, *const u16, usize, *mut c_char, usize, *mut usize) -> c_int;
type FinishSession = unsafe extern "C" fn(*mut c_void, u32, *mut c_void) -> c_int;
type ServiceEnvironment = unsafe extern "C" fn(*mut c_void, *mut EnvironmentView) -> c_int;
type ApplyBaseLayer =
    unsafe extern "C" fn(*mut c_void, *const c_void, c_int, *const c_char) -> c_int;

#[derive(Default)]
#[repr(C)]
struct EnvironmentView {
    deployer_running: c_int,
    render: c_int,
    dark: c_int,
}

#[derive(Clone, Copy)]
#[repr(C)]
struct NativeUi {
    session_effects: Option<SessionEffects>,
    hide_candidates: Option<NativeEffect>,
    move_candidates: Option<NativeCall>,
    prepare_session: Option<PrepareSession>,
    normalize_app: Option<NormalizeApp>,
    finish_session: Option<FinishSession>,
    clear_styles: Option<NativeEffect>,
    service_environment: Option<ServiceEnvironment>,
    apply_base_layer: Option<ApplyBaseLayer>,
    warmup_base_style: Option<NativeEffect>,
}

#[cfg(feature = "native-engine")]
struct UiCallbacks {
    session_effects: SessionEffects,
    hide_candidates: NativeEffect,
    move_candidates: NativeCall,
    prepare_session: PrepareSession,
    normalize_app: NormalizeApp,
    finish_session: FinishSession,
    clear_styles: NativeEffect,
    service_environment: ServiceEnvironment,
    apply_base_layer: ApplyBaseLayer,
    warmup_base_style: NativeEffect,
}

#[cfg(feature = "native-engine")]
impl NativeUi {
    fn validated(self) -> Option<UiCallbacks> {
        Some(UiCallbacks {
            session_effects: self.session_effects?,
            hide_candidates: self.hide_candidates?,
            move_candidates: self.move_candidates?,
            prepare_session: self.prepare_session?,
            normalize_app: self.normalize_app?,
            finish_session: self.finish_session?,
            clear_styles: self.clear_styles?,
            service_environment: self.service_environment?,
            apply_base_layer: self.apply_base_layer?,
            warmup_base_style: self.warmup_base_style?,
        })
    }
}

#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct EngineView {
    engine: *mut c_void,
    registry: *mut c_void,
    policy: *mut c_void,
    presentation: *mut c_void,
}

impl EngineView {
    const EMPTY: Self = Self {
        engine: std::ptr::null_mut(),
        registry: std::ptr::null_mut(),
        policy: std::ptr::null_mut(),
        presentation: std::ptr::null_mut(),
    };
}

#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct ServerOptions {
    trace_requests: u32,
    ascii_enable: u32,
    ascii_disable: u32,
}

#[cfg(feature = "native-engine")]
struct ValidatedOptions {
    trace_requests: bool,
    ascii_enable: std::num::NonZeroU32,
    ascii_disable: std::num::NonZeroU32,
}

#[cfg(feature = "native-engine")]
impl ServerOptions {
    fn validated(self) -> Option<ValidatedOptions> {
        let ascii_enable = std::num::NonZeroU32::new(self.ascii_enable)?;
        let ascii_disable = std::num::NonZeroU32::new(self.ascii_disable)?;
        (ascii_enable != ascii_disable).then_some(ValidatedOptions {
            trace_requests: self.trace_requests != 0,
            ascii_enable,
            ascii_disable,
        })
    }
}

#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct Callbacks {
    request: Option<NativeCall>,
    shutdown: Option<NativeEffect>,
    listener_failed: Option<NativeFailure>,
    ui: NativeUi,
}

struct NativeHost {
    request: Option<NativeCall>,
    shutdown: Option<NativeEffect>,
    listener_failed: Option<NativeFailure>,
    context: *mut c_void,
    #[cfg(feature = "native-engine")]
    ui: UiCallbacks,
    #[cfg(feature = "native-engine")]
    binding: engine::EngineBinding,
    #[cfg(feature = "native-engine")]
    options: ValidatedOptions,
}

// SAFETY: the native caller keeps the context alive until Runtime::stop
// joins every worker. Moving the copied callbacks is safe; native handler
// calls run under Dispatcher, while shutdown/failure only notify the host.
unsafe impl Send for NativeHost {}
// SAFETY: concurrent callback access obeys the same serialization contract.
unsafe impl Sync for NativeHost {}

impl NativeHost {
    fn invoke(
        &self,
        _dispatcher: &Dispatcher,
        invocation: Invocation,
        body: &[u8],
        reply: &mut ReplyWriter<'_>,
    ) -> io::Result<Outcome<SessionRollback>> {
        #[cfg(feature = "native-engine")]
        if let Some(result) = self.dispatch_engine(_dispatcher, invocation, body, reply) {
            return result;
        }
        // Production only delegates non-engine tray actions. The independent
        // native-host test build uses a single mock callback for all commands.
        #[cfg(feature = "native-engine")]
        if !matches!(
            invocation.operation,
            Operation::TrayCommand
                | Operation::ReloadRenderPreferences
                | Operation::ReloadFrontendConfig
        ) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let call = self.request.ok_or(io::ErrorKind::InvalidInput)?;
        let request = NativeRequest::new(invocation, body, reply);
        let mut value = 0;
        // SAFETY: scoped borrowed body/reply and writable return storage;
        // the native callback is synchronous and must not unwind.
        if unsafe { call(self.context, &request, &mut value) } == 0 {
            return Err(io::ErrorKind::Other.into());
        }
        Ok(Outcome::value(value))
    }

    fn shutdown(&self) {
        if let Some(shutdown) = self.shutdown {
            // SAFETY: context lives throughout the listener; this callback
            // only posts a shutdown message and cannot unwind.
            unsafe { shutdown(self.context) };
        }
    }

    fn listen(&self, dispatcher: &Dispatcher, name: &[u16], stop: &Cancellation) -> io::Result<()> {
        server::listen(name, true, stop, |frame, reply| {
            dispatcher.handle(
                frame.header,
                reply,
                || stop.requested(),
                |invocation, reply| {
                    self.invoke(dispatcher, invocation, frame.body.as_bytes(), reply)
                },
                |ack, rollback, reply| {
                    #[cfg(feature = "native-engine")]
                    {
                        self.acknowledge_session(dispatcher, ack, rollback, reply)
                    }
                    #[cfg(not(feature = "native-engine"))]
                    {
                        let _ = rollback;
                        reply.send(ReplyHeader(ack))
                    }
                },
                || self.shutdown(),
            )
        })
    }

    fn failure(&self, error: u32) {
        if let Some(failed) = self.listener_failed {
            // SAFETY: NativeHost retains the context until this worker returns.
            unsafe { failed(self.context, error) };
        } else {
            self.shutdown();
        }
    }
}
