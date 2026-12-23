//! The temporary native presentation/handler boundary. Rust owns the
//! dispatch gate, protocol interpretation, acknowledgement and shutdown.
//! C++ callbacks only perform native/engine effects and append reply text.

#[cfg(feature = "native-engine")]
mod engine;
mod runtime;
mod startup;

use std::ffi::{c_int, c_void};
use std::io;

use weasel_ipc::{
    ReplyHeader,
    server::{self, Cancellation, ReplyWriter},
};

use crate::dispatch::{Dispatcher, InputPosition, Invocation, Operation};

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

#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct EngineBinding {
    engine: *const c_void,
    registry: *mut c_void,
    trace_requests: u32,
}

impl EngineBinding {
    fn valid(&self, callbacks: &Callbacks) -> bool {
        if self.engine.is_null() && self.registry.is_null() {
            return true;
        }
        cfg!(feature = "native-engine")
            && !self.engine.is_null()
            && !self.registry.is_null()
            && callbacks.session_effects.is_some()
    }
}

#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct Callbacks {
    find_session: Option<NativeCall>,
    start_session: Option<NativeCall>,
    end_session: Option<NativeCall>,
    process_key: Option<NativeCall>,
    focus_in: Option<NativeCall>,
    focus_out: Option<NativeCall>,
    input_position: Option<NativeCall>,
    start_maintenance: Option<NativeCall>,
    end_maintenance: Option<NativeCall>,
    commit_composition: Option<NativeCall>,
    clear_composition: Option<NativeCall>,
    select_candidate: Option<NativeCall>,
    highlight_candidate: Option<NativeCall>,
    change_page: Option<NativeCall>,
    tray_command: Option<NativeCall>,
    shutdown: Option<NativeEffect>,
    listener_failed: Option<NativeFailure>,
    session_effects: Option<SessionEffects>,
}

struct NativeHost {
    callbacks: Callbacks,
    context: *mut c_void,
    #[cfg(feature = "native-engine")]
    binding: EngineBinding,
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
        invocation: Invocation,
        body: &[u8],
        reply: &mut ReplyWriter<'_>,
    ) -> io::Result<u32> {
        #[cfg(feature = "native-engine")]
        if let Some(result) = self.dispatch_engine(invocation, reply) {
            return result;
        }
        use Operation::*;
        let callbacks = &self.callbacks;
        let call = match invocation.operation {
            FindSession => callbacks.find_session,
            StartSession => callbacks.start_session,
            EndSession => callbacks.end_session,
            ProcessKey => callbacks.process_key,
            FocusIn => callbacks.focus_in,
            FocusOut => callbacks.focus_out,
            InputPosition => callbacks.input_position,
            StartMaintenance => callbacks.start_maintenance,
            EndMaintenance => callbacks.end_maintenance,
            CommitComposition => callbacks.commit_composition,
            ClearComposition => callbacks.clear_composition,
            SelectCandidate => callbacks.select_candidate,
            HighlightCandidate => callbacks.highlight_candidate,
            ChangePage => callbacks.change_page,
            TrayCommand => callbacks.tray_command,
        }
        .ok_or(io::ErrorKind::InvalidInput)?;
        let request = NativeRequest::new(invocation, body, reply);
        let mut value = 0;
        // SAFETY: scoped borrowed body/reply and writable return storage;
        // the native callback is synchronous and must not unwind.
        if unsafe { call(self.context, &request, &mut value) } == 0 {
            return Err(io::ErrorKind::Other.into());
        }
        Ok(value)
    }

    fn shutdown(&self) {
        if let Some(shutdown) = self.callbacks.shutdown {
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
                |invocation, reply| self.invoke(invocation, frame.body.as_bytes(), reply),
                |ack, reply| reply.send(ReplyHeader(ack)),
                || self.shutdown(),
            )
        })
    }

    fn failure(&self, error: u32) {
        if let Some(failed) = self.callbacks.listener_failed {
            // SAFETY: NativeHost retains the context until this worker returns.
            unsafe { failed(self.context, error) };
        } else {
            self.shutdown();
        }
    }
}
