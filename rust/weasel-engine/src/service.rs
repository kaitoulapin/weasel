//! Weasel's service lifecycle over the restartable safe librime runtime.
//! Native Windows code probes the deployer mutex and renders style layers;
//! this module owns startup decisions and ordered session cleanup.
use std::ffi::CStr;

use rime_api::{Config, MaintenanceOutcome};

use crate::SessionEngine;
use crate::policy::Policy;
use crate::presentation::{
    Presentation,
    theme::{self, Layer},
};
use crate::registry::SessionRegistry;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(i32)]
pub(crate) enum ServiceState {
    #[default]
    Stopped,
    Ready,
    DeployerRunning,
    MaintenanceFinished,
    Failed,
}

impl ServiceState {
    fn allows_config(self) -> bool {
        matches!(self, Self::Ready | Self::MaintenanceFinished)
    }
}

pub(crate) struct StartupOptions {
    pub(crate) deployer_running: bool,
    pub(crate) resume_only: bool,
    pub(crate) render: bool,
    pub(crate) dark: bool,
}

pub(crate) struct StartupResult {
    pub(crate) state: ServiceState,
    pub(crate) attempted: bool,
    pub(crate) style_loaded: bool,
}

/// Keep service policy separate from the lifetime of the raw runtime. After
/// a completed maintenance check the old frontend remains disabled until a
/// later resume request, even though the native runtime is already running.
pub(crate) fn initialize(
    engine: &mut SessionEngine<'_>,
    sessions: &mut SessionRegistry,
    policy: &mut Policy,
    presentation: &mut Presentation,
    options: StartupOptions,
    mut apply: impl FnMut(&Config<'_>, Layer, &CStr) -> bool,
) -> StartupResult {
    if options.resume_only && engine.service_state == ServiceState::Ready {
        return StartupResult {
            state: engine.service_state,
            attempted: false,
            style_loaded: false,
        };
    }
    engine.service_state = if options.deployer_running {
        ServiceState::DeployerRunning
    } else {
        match engine.start() {
            Ok(MaintenanceOutcome::NotStarted) => ServiceState::Ready,
            Ok(MaintenanceOutcome::Completed(_)) => ServiceState::MaintenanceFinished,
            Err(_) => ServiceState::Failed,
        }
    };
    let mut result = StartupResult {
        state: engine.service_state,
        attempted: true,
        style_loaded: false,
    };
    if !result.state.allows_config() {
        return result;
    }

    if let Some(runtime) = engine.runtime()
        && let Ok(Some(config)) = runtime.open_config_cstr(c"weasel")
    {
        if options.render {
            presentation.dark = options.dark;
            if !theme::base(&config, presentation.dark, |config, layer, name| {
                if !apply(config, layer, name) {
                    return false;
                }
                if layer == Layer::Base {
                    policy.load_notifications(config, true);
                }
                true
            }) {
                // The native adapter rethrows its captured exception after
                // the config handle and Rust borrow have been dropped.
                return result;
            }
            result.style_loaded = true;
        }
        if let Ok(Some(global_ascii)) = config.boolean_cstr(c"global_ascii") {
            sessions.set_global_ascii(global_ascii);
        }
        presentation.configure(&config);
        policy.load_app_options(&config);
    }
    presentation.remember_schema(c"");
    result
}

pub(crate) fn stop(engine: &mut SessionEngine<'_>, sessions: &mut SessionRegistry) -> ServiceState {
    // The IPC registry's logical sessions must be retired before the API
    // finalizes any remaining native resources. Repeated calls are harmless.
    sessions.close_all(engine);
    engine.stop();
    engine.service_state = ServiceState::Stopped;
    engine.service_state
}
