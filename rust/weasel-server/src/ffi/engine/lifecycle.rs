//! Session creation and maintenance orchestration over the safe engine API.

use std::{
    ffi::CString,
    io,
    num::NonZeroU32,
    panic::{AssertUnwindSafe, catch_unwind},
    ptr,
};

use weasel_engine::{
    ERASE_STYLE_EFFECT, REFRESH_EFFECT, ServiceState, StartupOptions, client_app_span,
    initialize_service, stop_service,
};
use weasel_ipc::{ReplyHeader, server::ReplyWriter};

use super::NativeHost;
use crate::dispatch::{Dispatcher, Invocation, Outcome};
use crate::ffi::EnvironmentView;

// The old handler parsed WEASEL_IPC_BUFFER_LENGTH UTF-16 units, with the
// remainder of the received buffer zero-filled. No complete newline can
// occur in that padding, so reading the bounded actual units is equivalent.
const CLIENT_METADATA_UNITS: usize = 2048;

/// Owned rollback metadata; it deliberately holds no raw borrow across the
/// transport write (which must happen after releasing the dispatch gate).
pub(in crate::ffi) struct SessionRollback {
    invocation: Invocation,
    id: NonZeroU32,
    previous_active: u32,
}

/// Two-phase announcement: a newly allocated session remains provisional until
/// native preparation *and* the protocol acknowledgement have succeeded.
/// The early guard drops while the dispatch gate is held; the transport
/// guard reacquires it only on failure, never while waiting for a reply.
struct Announcement<'a, 'pipe> {
    host: &'a NativeHost,
    rollback: Option<SessionRollback>,
    reply: &'a mut ReplyWriter<'pipe>,
    dispatcher: Option<&'a Dispatcher>,
}

impl Announcement<'_, '_> {
    fn into_outcome(mut self) -> Outcome<SessionRollback> {
        let rollback = self.rollback.take().expect("provisional session");
        Outcome::with_rollback(rollback.id.get(), rollback)
    }

    fn commit(&mut self) {
        self.rollback = None;
    }
}

impl Drop for Announcement<'_, '_> {
    fn drop(&mut self) {
        let Some(rollback) = self.rollback.take() else {
            return;
        };
        // Do not unwind a second time from cleanup of a panicking callback.
        let _ = catch_unwind(AssertUnwindSafe(|| {
            let cleanup = || self.host.rollback_session(rollback, self.reply);
            if let Some(dispatcher) = self.dispatcher {
                dispatcher.run_locked(cleanup);
            } else {
                cleanup();
            }
        }));
    }
}

impl NativeHost {
    fn state(&self) -> ServiceState {
        // SAFETY: the binding is valid under the runtime dispatch gate.
        unsafe { &*self.engine() }.service_state()
    }

    pub(super) fn enter_maintenance(
        &self,
        invocation: Invocation,
        reply: &mut ReplyWriter<'_>,
    ) -> io::Result<u32> {
        // SAFETY: distinct, live mutable owners under the gate. No callback
        // is called until these borrows have ended.
        stop_service(unsafe { &mut *self.engine() }, unsafe {
            &mut *self.registry()
        });
        self.ui_effect(self.callbacks.ui.clear_styles)?;
        self.session_effects(invocation, 0, REFRESH_EFFECT, false, reply)?;
        Ok(0)
    }

    pub(super) fn resume_service(
        &self,
        invocation: Invocation,
        reply: &mut ReplyWriter<'_>,
    ) -> io::Result<()> {
        // An already-ready service must not query the deployer lock or dark
        // mode. It still invalidates existing sessions after a resume.
        if self.state() != ServiceState::Ready {
            let mut environment = EnvironmentView::default();
            let query = self.callbacks.ui.service_environment.expect("validated UI");
            // SAFETY: writable local view, no engine references held.
            Self::require_ok(unsafe { query(self.context, &mut environment) })?;
            let apply = self.callbacks.ui.apply_base_layer.expect("validated UI");
            let mut render_failed = false;
            // SAFETY: these four separate handles are borrowed exclusively
            // under the gate. apply_base_layer is a *config-only* rendering
            // callback, which must not re-enter the independent owners.
            let result = initialize_service(
                unsafe { &mut *self.engine() },
                unsafe { &mut *self.registry() },
                unsafe { &mut *self.policy() },
                unsafe { &mut *self.presentation() },
                StartupOptions {
                    deployer_running: environment.deployer_running != 0,
                    resume_only: true,
                    render: environment.render != 0,
                    dark: environment.dark != 0,
                },
                |config, layer, name| {
                    // SAFETY: config and name are scoped to this callback;
                    // native renderer may query the configuration only.
                    let ok = unsafe {
                        apply(
                            self.context,
                            ptr::from_ref(config).cast(),
                            layer as i32,
                            name.as_ptr(),
                        )
                    } != 0;
                    render_failed |= !ok;
                    ok
                },
            );
            if render_failed {
                return Err(io::Error::other("native base style rendering failed"));
            }
            if result.style_loaded {
                self.ui_effect(self.callbacks.ui.warmup_base_style)?;
            }
            if result.attempted {
                self.session_effects(invocation, 0, REFRESH_EFFECT, false, reply)?;
            }
        }
        // Preserve the historical order: status update first, then retire
        // logical sessions and their independent native styles.
        // SAFETY: any native rendering callback has returned.
        unsafe { &mut *self.registry() }.close_all(unsafe { &*self.engine() });
        self.ui_effect(self.callbacks.ui.clear_styles)
    }

    fn app_name(&self, body: &[u8]) -> io::Result<CString> {
        let units: Vec<_> = body
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .take(CLIENT_METADATA_UNITS)
            .map(u16::from_le_bytes)
            .collect();
        let Some(range) = client_app_span(&units) else {
            return Ok(CString::default());
        };
        let name = &units[range];
        // UTF-8 needs at most three bytes per UTF-16 unit.
        let mut output = vec![0u8; name.len() * 3 + 1];
        let mut written = 0;
        let normalize = self.callbacks.ui.normalize_app.expect("validated UI");
        // SAFETY: live input/output buffers, and no borrowed engine state.
        Self::require_ok(unsafe {
            normalize(
                self.context,
                name.as_ptr(),
                name.len(),
                output.as_mut_ptr().cast(),
                output.len(),
                &mut written,
            )
        })?;
        if written > output.len() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        output.truncate(written);
        // The old wide-to-UTF8 adapter truncates an embedded NUL.
        if let Some(nul) = output.iter().position(|&byte| byte == 0) {
            output.truncate(nul);
        }
        CString::new(output).map_err(io::Error::other)
    }

    fn rollback_session(&self, rollback: SessionRollback, reply: &mut ReplyWriter<'_>) {
        // SAFETY: called only with the dispatch gate held, and no native
        // effects or other borrows are live. Retire precisely this session.
        let engine = unsafe { &*self.engine() };
        unsafe { &mut *self.registry() }.discard_unpublished(
            engine,
            rollback.id,
            rollback.previous_active,
        );
        // The native style may have been created even if prepare failed.
        // This callback erases only the provisional session's style.
        let _ = self.session_effects(
            rollback.invocation,
            rollback.id.get(),
            ERASE_STYLE_EFFECT,
            false,
            reply,
        );
    }

    pub(in crate::ffi) fn acknowledge_session(
        &self,
        dispatcher: &Dispatcher,
        ack: u32,
        rollback: Option<SessionRollback>,
        reply: &mut ReplyWriter<'_>,
    ) -> io::Result<()> {
        let mut announcement = Announcement {
            host: self,
            rollback,
            reply,
            dispatcher: Some(dispatcher),
        };
        announcement.reply.send(ReplyHeader(ack))?;
        announcement.commit();
        Ok(())
    }

    pub(super) fn start_session(
        &self,
        invocation: Invocation,
        body: &[u8],
        reply: &mut ReplyWriter<'_>,
    ) -> io::Result<Outcome<SessionRollback>> {
        if self.state() != ServiceState::Ready {
            self.resume_service(invocation, reply)?;
            if self.state() != ServiceState::Ready {
                return Ok(Outcome::value(0));
            }
        }
        // SAFETY: valid binding, exclusive gate. Native style callbacks
        // may query registry entries, so release this mutable borrow first.
        let (id, previous_active) = {
            let engine = unsafe { &*self.engine() };
            let registry = unsafe { &mut *self.registry() };
            (registry.create(engine), registry.active())
        };
        let Some(id) = id else {
            return Ok(Outcome::value(0));
        };
        let announcement = Announcement {
            host: self,
            rollback: Some(SessionRollback {
                invocation,
                id,
                previous_active,
            }),
            reply,
            dispatcher: None,
        };
        let id = id.get();
        let mut inline_preedit = 0;
        let prepare = self.callbacks.ui.prepare_session.expect("validated UI");
        // SAFETY: callback initializes style storage and returns an independent value.
        Self::require_ok(unsafe { prepare(self.context, id, &mut inline_preedit) })?;

        let app = self.app_name(body)?;
        // SAFETY: all native callbacks have returned; configuration operates
        // under the same gate and does not re-enter the native presentation.
        {
            let engine = unsafe { &*self.engine() };
            let session = unsafe { &*self.registry() }.lookup(id);
            unsafe { &*self.policy() }.configure_client(engine, session, &app, inline_preedit != 0);
        }
        let finish = self.callbacks.ui.finish_session.expect("validated UI");
        // SAFETY: response writer is scoped to this request; no engine borrow
        // survives the native response and rendering callbacks.
        Self::require_ok(unsafe {
            finish(
                self.context,
                id,
                ptr::from_mut(&mut *announcement.reply).cast(),
            )
        })?;
        // Preserve the native ordering: activation follows rendering.
        unsafe { &mut *self.registry() }.set_active(id);
        Ok(announcement.into_outcome())
    }
}
