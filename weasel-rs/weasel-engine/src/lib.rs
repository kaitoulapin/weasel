//! Rime session policy for Weasel, independent of Windows UI and IPC.

mod config_read;
pub use config_read::ConfigRead;
mod dispatch;
#[allow(
    unsafe_code,
    reason = "native ABI boundary; keep foreign pointer access here"
)]
#[cfg(feature = "native-fixture")]
mod ffi;
mod frontend;
mod global_schema;
pub use frontend::{EngineProfile, Frontend, NotificationFrame, UiEffect};
mod preferences;
pub use preferences::RendererPreferences;
mod key;
mod policy;
mod presentation;
mod registry;
mod response;
mod service;
mod session;
mod state;

#[cfg(feature = "native-fixture")]
#[doc(hidden)]
pub use ffi::config::WeaselConfig;
#[cfg(feature = "native-fixture")]
pub use ffi::runtime::RuntimeTraitsView;
pub use state::EngineState;

pub use dispatch::{
    Command as SessionCommand, NativeEffects, Plan as SessionPlan, client_app as client_app_span,
    dispatch as dispatch_session,
};
pub use key::KeyEvent;
pub use policy::Policy as EnginePolicy;
pub use presentation::{Presentation, styles::SessionStyles, theme::Layer as StyleLayer};
pub use registry::{SessionPresence, SessionRegistry};
pub use response::{EncodedResponse, build_response};
pub use rime_api::PageDirection;
pub use service::{
    ServiceState, StartupOptions, StartupResult, initialize as initialize_service,
    stop as stop_service,
};
pub use session::SessionEngine;

// The server links a single Rust static archive, including the existing
// common style/localization exports, rather than two copies of Rust std.
use weasel_core as _;

#[cfg(test)]
mod tests;
