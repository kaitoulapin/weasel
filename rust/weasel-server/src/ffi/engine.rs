//! Direct Rust-to-Rust session dispatch. The Rust runtime owns the
//! stable engine state; C++ receives only actual presentation effects.

mod lifecycle;
pub(super) use lifecycle::SessionRollback;

use std::{ffi::c_int, io};

use weasel_engine::{
    EnginePolicy, KeyEvent, Presentation, SessionCommand, SessionEngine, SessionRegistry,
    dispatch_session,
};
use weasel_ipc::server::ReplyWriter;

use super::{NativeEffect, NativeHost, NativeRequest};
use crate::dispatch::{Invocation, Operation, Outcome};

impl NativeHost {
    fn engine(&self) -> *mut SessionEngine {
        self.view.engine.cast()
    }

    fn registry(&self) -> *mut SessionRegistry {
        self.view.registry.cast()
    }

    fn policy(&self) -> *mut EnginePolicy {
        self.view.policy.cast()
    }

    fn presentation(&self) -> *mut Presentation {
        self.view.presentation.cast()
    }

    // Only called with a validated nonempty binding, under the dispatch
    // gate. Never hold an engine/registry borrow across a UI effect.
    pub(super) fn dispatch_engine(
        &self,
        invocation: Invocation,
        body: &[u8],
        reply: &mut ReplyWriter<'_>,
    ) -> Option<io::Result<Outcome<SessionRollback>>> {
        use Operation as Op;
        let command = match invocation.operation {
            Op::StartSession => return Some(self.start_session(invocation, body, reply)),
            Op::StartMaintenance => {
                return Some(
                    self.enter_maintenance(invocation, reply)
                        .map(Outcome::value),
                );
            }
            Op::EndMaintenance => {
                return Some(
                    self.resume_service(invocation, reply)
                        .map(|()| Outcome::value(0)),
                );
            }
            Op::FindSession => SessionCommand::Find,
            Op::EndSession => SessionCommand::Remove,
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
            Op::FocusOut => SessionCommand::FocusOut,
            Op::InputPosition => SessionCommand::Position,
            Op::TrayCommand => {
                // Native OnCommand interprets LOWORD(wParam), even on x64.
                let menu = invocation.parameter & 0xffff;
                let enabled = if menu == self.options.ascii_enable {
                    true
                } else if menu == self.options.ascii_disable {
                    false
                } else {
                    // Opening windows/folders, updating, etc. are native
                    // shell effects, not engine operations.
                    return None;
                };
                SessionCommand::SetOption(c"ascii_mode", enabled)
            }
        };

        Some(
            self.run_session_command(invocation, command, reply)
                .map(Outcome::value),
        )
    }

    fn run_session_command(
        &self,
        invocation: Invocation,
        command: SessionCommand<'_>,
        reply: &mut ReplyWriter<'_>,
    ) -> io::Result<u32> {
        use Operation as Op;
        // Hiding/moving the native window precedes engine dispatch, even
        // when maintenance disables the requested session operation.
        match invocation.operation {
            Op::EndSession | Op::FocusOut => self.ui_effect(self.callbacks.ui.hide_candidates)?,
            Op::InputPosition => {
                let request = NativeRequest::new(invocation, &[], reply);
                let callback = self.callbacks.ui.move_candidates.expect("validated UI");
                let mut unused = 0;
                // SAFETY: no engine references exist, and the callback owns
                // only a scoped request and writable return word.
                Self::require_ok(unsafe { callback(self.context, &request, &mut unused) })?;
            }
            _ => {}
        }

        // SAFETY: borrowed handles are stable and the dispatch gate
        // serializes requests and native UI effects. The returned plan owns
        // its values, so both borrows end before calling presentation.
        let plan = {
            let engine = unsafe { &*self.engine() };
            let registry = unsafe { &mut *self.registry() };
            dispatch_session(engine, registry, invocation.session_id, command)
        };
        self.session_effects(
            invocation,
            plan.target(),
            plan.native_effects(),
            plan.handled(),
            reply,
        )?;
        // SAFETY: native presentation has completed, and the gate is held.
        plan.finish_activation(unsafe { &mut *self.registry() });
        Ok(match invocation.operation {
            Op::FindSession => {
                if plan.handled() {
                    invocation.session_id
                } else {
                    0
                }
            }
            Op::TrayCommand => 1, // Native OnCommand acknowledged ASCII mode.
            _ => u32::from(plan.handled()),
        })
    }

    fn require_ok(result: c_int) -> io::Result<()> {
        if result == 0 {
            Err(io::Error::other("native presentation effect failed"))
        } else {
            Ok(())
        }
    }

    fn ui_effect(&self, callback: Option<NativeEffect>) -> io::Result<()> {
        let callback = callback.expect("validated UI");
        // SAFETY: no engine borrow escapes; the native context is live.
        Self::require_ok(unsafe { callback(self.context) })
    }

    fn session_effects(
        &self,
        invocation: Invocation,
        target: u32,
        effects: u32,
        handled: bool,
        reply: &mut ReplyWriter<'_>,
    ) -> io::Result<()> {
        if effects == 0 && self.options.trace_requests == 0 {
            return Ok(());
        }
        let callback = self.callbacks.ui.session_effects.expect("validated UI");
        let request = NativeRequest::new(invocation, &[], reply);
        // SAFETY: native presentation may use the existing FFI for temporary
        // engine snapshots; no Rust references into the state are held.
        Self::require_ok(unsafe {
            callback(self.context, &request, target, effects, handled.into())
        })
    }
}
