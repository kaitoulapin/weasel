//! Direct Rust-to-Rust session dispatch. The temporary native owner lends
//! the opaque state; C++ is only called for actual presentation effects.

use std::io;

use weasel_engine::{KeyEvent, SessionCommand, SessionEngine, SessionRegistry, dispatch_session};
use weasel_ipc::server::ReplyWriter;

use super::{NativeHost, NativeRequest};
use crate::dispatch::{Invocation, Operation};

impl NativeHost {
    pub(super) fn dispatch_engine(
        &self,
        invocation: Invocation,
        reply: &mut ReplyWriter<'_>,
    ) -> Option<io::Result<u32>> {
        if self.binding.engine.is_null() {
            return None;
        }
        use Operation as Op;
        let command = match invocation.operation {
            Op::FindSession => SessionCommand::Find,
            Op::ProcessKey => SessionCommand::Key(KeyEvent {
                code: invocation.keycode,
                modifiers: invocation.modifiers,
            }),
            Op::CommitComposition => SessionCommand::Commit,
            Op::ClearComposition => SessionCommand::Clear,
            Op::SelectCandidate => SessionCommand::Select(invocation.parameter as usize),
            Op::HighlightCandidate => SessionCommand::Highlight(invocation.parameter as usize),
            Op::ChangePage => SessionCommand::Page(invocation.parameter != 0),
            Op::FocusIn => SessionCommand::FocusIn,
            // Session initialization, maintenance and operations with native
            // pre-effects stay in the existing adapter for now.
            _ => return None,
        };

        let engine = self.binding.engine.cast::<SessionEngine<'static>>();
        let registry = self.binding.registry.cast::<SessionRegistry>();
        // SAFETY: start validates both handles. Dispatcher serializes every
        // request and native theme effect; the host owns these allocations
        // until stop joins. End the borrows before invoking native effects,
        // which may call engine snapshot APIs or mutate registry state.
        let plan = {
            let engine = unsafe { &*engine };
            let registry = unsafe { &mut *registry };
            dispatch_session(engine, registry, invocation.session_id, command)
        };

        let effects = plan.native_effects();
        if effects != 0 || self.binding.trace_requests != 0 {
            let callback = self
                .callbacks
                .session_effects
                .expect("validated engine binding");
            let request = NativeRequest::new(invocation, &[], reply);
            // SAFETY: temporary request/reply storage and native context are
            // live. No Rust references into the engine/registry are held.
            if unsafe {
                callback(
                    self.context,
                    &request,
                    plan.target(),
                    effects,
                    plan.handled().into(),
                )
            } == 0
            {
                return Some(Err(io::ErrorKind::Other.into()));
            }
        }
        // SAFETY: native callback has returned; regain the exclusive registry
        // borrow and preserve activation after the response and refresh.
        plan.finish_activation(unsafe { &mut *registry });
        Some(Ok(if invocation.operation == Op::FindSession {
            if plan.handled() {
                invocation.session_id
            } else {
                0
            }
        } else {
            u32::from(plan.handled())
        }))
    }
}
