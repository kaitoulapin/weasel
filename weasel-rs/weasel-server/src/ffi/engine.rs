//! Direct Rust-to-Rust session dispatch. The Rust runtime owns the
//! stable engine state; C++ receives only actual presentation effects.

mod lifecycle;
pub(super) use lifecycle::SessionRollback;

use std::{ffi::c_int, io, ptr::NonNull};

use weasel_engine::{
    EnginePolicy, KeyEvent, NativeEffects, PageDirection, Presentation, SessionCommand,
    SessionEngine, SessionRegistry, dispatch_session,
};
use weasel_ipc::server::ReplyWriter;

use super::{EngineView, NativeEffect, NativeHost, NativeRequest};
use crate::dispatch::{Dispatcher, Invocation, Operation, Outcome};

/// Validated pointers to the four stable runtime owners. The native ABI keeps
/// its opaque view; the Rust request handler never interprets null pointers
/// or casts them again.
pub(super) struct EngineBinding {
    engine: NonNull<SessionEngine>,
    registry: NonNull<SessionRegistry>,
    policy: NonNull<EnginePolicy>,
    presentation: NonNull<Presentation>,
}

impl EngineBinding {
    pub(super) fn from_view(view: EngineView) -> Option<Self> {
        Some(Self {
            engine: NonNull::new(view.engine.cast())?,
            registry: NonNull::new(view.registry.cast())?,
            policy: NonNull::new(view.policy.cast())?,
            presentation: NonNull::new(view.presentation.cast())?,
        })
    }
}

impl NativeHost {
    fn engine(&self) -> *mut SessionEngine {
        self.binding.engine.as_ptr()
    }

    fn registry(&self) -> *mut SessionRegistry {
        self.binding.registry.as_ptr()
    }

    fn policy(&self) -> *mut EnginePolicy {
        self.binding.policy.as_ptr()
    }

    fn presentation(&self) -> *mut Presentation {
        self.binding.presentation.as_ptr()
    }

    // Only called with a validated nonempty binding, under the dispatch
    // gate. Never hold an engine/registry borrow across a UI effect.
    pub(super) fn dispatch_engine(
        &self,
        dispatcher: &Dispatcher,
        invocation: Invocation,
        body: &[u8],
        reply: &mut ReplyWriter<'_>,
    ) -> Option<io::Result<Outcome<SessionRollback>>> {
        use Operation as Op;
        let command = match invocation.operation {
            Op::StartSession => {
                return Some(self.start_session(dispatcher, invocation, body, reply));
            }
            Op::StartMaintenance => {
                return Some(
                    self.enter_maintenance(dispatcher, invocation, reply)
                        .map(Outcome::value),
                );
            }
            Op::EndMaintenance => {
                return Some(
                    self.resume_service(dispatcher, invocation, reply)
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
            Op::ChangePage => SessionCommand::Page(if invocation.parameter != 0 {
                PageDirection::Previous
            } else {
                PageDirection::Next
            }),
            Op::FocusIn => SessionCommand::FocusIn,
            Op::FocusOut => SessionCommand::FocusOut,
            Op::InputPosition => SessionCommand::Position,
            Op::ReloadRenderPreferences | Op::ReloadFrontendConfig => return None,
            Op::TrayCommand => {
                // Native OnCommand interprets LOWORD(wParam), even on x64.
                let menu = invocation.parameter & 0xffff;
                let enabled = if menu == self.options.ascii_enable.get() {
                    true
                } else if menu == self.options.ascii_disable.get() {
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
            Op::EndSession | Op::FocusOut => self.ui_effect(self.ui.hide_candidates)?,
            Op::InputPosition => {
                let request = NativeRequest::new(invocation, &[], reply);
                let callback = self.ui.move_candidates;
                let mut unused = 0;
                // SAFETY: no engine references exist, and the callback owns
                // only a scoped request and writable return word.
                Self::require_ok(unsafe { callback(self.context, &request, &mut unused) })?;
            }
            _ => {}
        }

        let plan = {
            // SAFETY: the stable, disjoint handles are protected by the gate.
            // The plan owns its values; borrows end before native presentation.
            let (engine, registry) = unsafe { (&*self.engine(), &mut *self.registry()) };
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

    fn ui_effect(&self, callback: NativeEffect) -> io::Result<()> {
        // SAFETY: no engine borrow escapes; the native context is live.
        Self::require_ok(unsafe { callback(self.context) })
    }

    fn session_effects(
        &self,
        invocation: Invocation,
        target: u32,
        effects: NativeEffects,
        handled: bool,
        reply: &mut ReplyWriter<'_>,
    ) -> io::Result<()> {
        if effects.is_empty() && !self.options.trace_requests {
            return Ok(());
        }
        let callback = self.ui.session_effects;
        let request = NativeRequest::new(invocation, &[], reply);
        // SAFETY: native presentation may use the existing FFI for temporary
        // engine snapshots; no Rust references into the state are held.
        Self::require_ok(unsafe {
            callback(
                self.context,
                &request,
                target,
                effects.bits(),
                handled.into(),
            )
        })
    }
}
