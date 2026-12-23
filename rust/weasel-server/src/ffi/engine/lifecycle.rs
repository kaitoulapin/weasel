//! Session creation and maintenance orchestration over the safe engine API.

use std::{ffi::CString, io, ptr};

use weasel_engine::{
    REFRESH_EFFECT, ServiceState, StartupOptions, client_app_span, initialize_service, stop_service,
};
use weasel_ipc::server::ReplyWriter;

use super::NativeHost;
use crate::dispatch::Invocation;
use crate::ffi::EnvironmentView;

// The old handler parsed WEASEL_IPC_BUFFER_LENGTH UTF-16 units, with the
// remainder of the received buffer zero-filled. No complete newline can
// occur in that padding, so reading the bounded actual units is equivalent.
const CLIENT_METADATA_UNITS: usize = 2048;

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

    pub(super) fn start_session(
        &self,
        invocation: Invocation,
        body: &[u8],
        reply: &mut ReplyWriter<'_>,
    ) -> io::Result<u32> {
        if self.state() != ServiceState::Ready {
            self.resume_service(invocation, reply)?;
            if self.state() != ServiceState::Ready {
                return Ok(0);
            }
        }
        // SAFETY: valid binding, exclusive gate. Native style callbacks
        // may query registry entries, so release this mutable borrow first.
        let id = unsafe { &mut *self.registry() }.create(unsafe { &*self.engine() });
        if id == 0 {
            return Ok(0);
        }
        let mut inline_preedit = 0;
        let prepare = self.callbacks.ui.prepare_session.expect("validated UI");
        // SAFETY: the callback initializes native style storage and returns
        // an independent value; no Rust references are live.
        Self::require_ok(unsafe { prepare(self.context, id, &mut inline_preedit) })?;

        let app = self.app_name(body)?;
        // SAFETY: all native callbacks have returned; client configuration
        // operates on the engine and policy under the same gate.
        {
            let engine = unsafe { &*self.engine() };
            let session = unsafe { &*self.registry() }.lookup(id);
            unsafe { &*self.policy() }.configure_client(engine, session, &app, inline_preedit != 0);
        }

        let finish = self.callbacks.ui.finish_session.expect("validated UI");
        // SAFETY: response writer is scoped to this request. Native style,
        // response, and UI refresh may make their existing snapshot calls.
        Self::require_ok(unsafe { finish(self.context, id, ptr::from_mut(reply).cast()) })?;
        // SAFETY: activation occurs only after those effects return.
        unsafe { &mut *self.registry() }.set_active(id);
        Ok(id)
    }
}
