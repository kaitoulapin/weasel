//! Generated, typed C++ interface. Callback-based presentation remains in its
//! explicit synchronous ABI; this bridge has no manually dereferenced pointers.
use super::config::{WeaselConfig, open_frontend_config, reload_frontend_config_for_fixture};
use super::operations::{
    active_session, engine_option, engine_service_state, engine_service_stop, policy_apply_inline,
    policy_load_notifications, policy_set_inline, schema_timeout, session_lookup, set_ascii_mode,
    tray_refresh_delayed,
};
use crate::{
    EnginePolicy as WeaselEnginePolicy, Presentation as WeaselPresentation,
    SessionEngine as WeaselEngine, SessionRegistry as WeaselSessionRegistry,
};

#[cxx::bridge]
pub(super) mod generated {
    struct ConfigNumber {
        found: bool,
        value: i32,
    }

    struct ConfigText {
        found: bool,
        value: String,
    }

    #[repr(i32)]
    enum WeaselServiceState {
        Stopped,
        Ready,
        DeployerRunning,
        Failed = 4,
    }

    extern "Rust" {
        type WeaselEngine;
        type WeaselSessionRegistry;
        type WeaselEnginePolicy;
        type WeaselPresentation;
        type WeaselConfig<'a>;

        /// The native owner must outlive the handle and serialize access.
        unsafe fn open_frontend_config<'a>(engine: &'a WeaselEngine) -> Box<WeaselConfig<'a>>;
        unsafe fn reload_frontend_config_for_fixture(engine: &mut WeaselEngine) -> bool;
        // Native host retains the referenced state under the dispatch gate.
        unsafe fn session_lookup(registry: &WeaselSessionRegistry, id: u32) -> usize;
        unsafe fn active_session(registry: &WeaselSessionRegistry) -> u32;
        unsafe fn engine_option(engine: &WeaselEngine, id: usize, name: &[u8]) -> bool;
        unsafe fn tray_refresh_delayed(engine: &WeaselEngine, id: usize) -> bool;
        unsafe fn set_ascii_mode(
            engine: &WeaselEngine,
            registry: &mut WeaselSessionRegistry,
            id: u32,
            enabled: bool,
        ) -> u32;
        unsafe fn policy_set_inline(engine: &WeaselEngine, id: usize, enabled: bool);
        unsafe fn policy_apply_inline(
            policy: &mut WeaselEnginePolicy,
            engine: &WeaselEngine,
            id: usize,
            force: bool,
            base: bool,
            current: bool,
            has_ui: bool,
        ) -> bool;
        unsafe fn policy_load_notifications(
            policy: &mut WeaselEnginePolicy,
            config: &WeaselConfig,
            initialize: bool,
        );
        unsafe fn schema_timeout(state: &WeaselPresentation, policy: &WeaselEnginePolicy) -> i32;
        unsafe fn engine_service_stop(
            engine: &mut WeaselEngine,
            registry: &mut WeaselSessionRegistry,
        ) -> WeaselServiceState;
        unsafe fn engine_service_state(engine: &WeaselEngine) -> WeaselServiceState;

        fn exists(self: &WeaselConfig) -> bool;
        fn vello_requested(self: &WeaselConfig) -> bool;
        fn independent_render_mode(self: &WeaselConfig) -> u8;
        fn renderer_priority(self: &WeaselConfig) -> u8;
        fn vello_gpu_backend(self: &WeaselConfig) -> String;
        fn integer(self: &WeaselConfig, key: &[u8]) -> ConfigNumber;
        fn boolean(self: &WeaselConfig, key: &[u8]) -> ConfigNumber;
        fn string(self: &WeaselConfig, key: &[u8]) -> ConfigText;
    }
}
