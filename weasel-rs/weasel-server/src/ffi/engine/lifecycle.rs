//! Session creation and maintenance orchestration over the safe engine API.

use std::{
    ffi::CString,
    io,
    num::NonZeroU32,
    panic::{AssertUnwindSafe, catch_unwind},
    ptr,
};

use weasel_engine::{
    NativeEffects, ServiceState, StartupOptions, client_app_span, initialize_service, stop_service,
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
        dispatcher: &Dispatcher,
        invocation: Invocation,
        reply: &mut ReplyWriter<'_>,
    ) -> io::Result<u32> {
        dispatcher.set_suspended(true);
        // SAFETY: distinct, live mutable owners under the gate. No callback
        // is called until these borrows have ended.
        stop_service(unsafe { &mut *self.engine() }, unsafe {
            &mut *self.registry()
        });
        self.ui_effect(self.ui.clear_styles)?;
        self.session_effects(invocation, 0, NativeEffects::REFRESH, false, reply)?;
        Ok(0)
    }

    pub(super) fn resume_service(
        &self,
        dispatcher: &Dispatcher,
        invocation: Invocation,
        reply: &mut ReplyWriter<'_>,
    ) -> io::Result<()> {
        // An already-ready service must not query the deployer lock or dark
        // mode. It still invalidates existing sessions after a resume.
        let _maintenance = (self.state() != ServiceState::Ready).then(|| dispatcher.maintenance());
        if self.state() != ServiceState::Ready {
            let mut environment = EnvironmentView::default();
            let query = self.ui.service_environment;
            // SAFETY: writable local view, no engine references held.
            Self::require_ok(unsafe { query(self.context, &mut environment) })?;
            let apply = self.ui.apply_base_layer;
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
                    let view = weasel_engine::WeaselConfig::borrowed(config);
                    // SAFETY: view and name are scoped to this callback;
                    // native renderer may query the configuration only.
                    let ok = unsafe {
                        apply(
                            self.context,
                            ptr::from_ref(&view).cast(),
                            layer as i32,
                            name.as_ptr(),
                        )
                    } != 0;
                    render_failed |= !ok;
                    ok
                },
            );
            dispatcher.set_suspended(result.state != ServiceState::Ready);
            #[cfg(feature = "desktop-host")]
            if let Some(error) = &result.frontend_error {
                weasel_platform::desktop::log(&format!("frontend deployment: {error}"));
            }
            if render_failed {
                return Err(io::Error::other("native base style rendering failed"));
            }
            if result.style_loaded {
                self.ui_effect(self.ui.warmup_base_style)?;
            }
            if result.attempted {
                self.session_effects(invocation, 0, NativeEffects::REFRESH, false, reply)?;
            }
        }
        // Preserve the historical order: status update first, then retire
        // logical sessions and their independent native styles.
        // SAFETY: any native rendering callback has returned.
        unsafe { &mut *self.registry() }.close_all(unsafe { &*self.engine() });
        self.ui_effect(self.ui.clear_styles)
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
        let normalize = self.ui.normalize_app;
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
        // SAFETY: the gate excludes all other registry access and it is disjoint from engine.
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
            NativeEffects::ERASE_STYLE,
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
        dispatcher: &Dispatcher,
        invocation: Invocation,
        body: &[u8],
        reply: &mut ReplyWriter<'_>,
    ) -> io::Result<Outcome<SessionRollback>> {
        if self.state() != ServiceState::Ready {
            self.resume_service(dispatcher, invocation, reply)?;
            if self.state() != ServiceState::Ready {
                return Ok(Outcome::value(0));
            }
        }
        let (id, previous_active) = {
            // SAFETY: the valid binding and dispatch gate guarantee disjoint
            // access. Neither borrow survives into native style callbacks.
            let (engine, registry) = unsafe { (&*self.engine(), &mut *self.registry()) };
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
        let prepare = self.ui.prepare_session;
        // SAFETY: callback initializes style storage and returns an independent value.
        Self::require_ok(unsafe { prepare(self.context, id, &mut inline_preedit) })?;

        let app = self.app_name(body)?;
        {
            // SAFETY: the native callbacks have returned. The gate protects
            // all three disjoint owners, and configure_client does not re-enter
            // native presentation.
            let (engine, registry, policy) =
                unsafe { (&*self.engine(), &*self.registry(), &*self.policy()) };
            policy.configure_client(engine, registry.lookup(id), &app, inline_preedit != 0);
        }
        let finish = self.ui.finish_session;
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
        // SAFETY: the synchronous rendering callback has returned; the gate is still held.
        unsafe { &mut *self.registry() }.set_active(id);
        Ok(announcement.into_outcome())
    }
}
