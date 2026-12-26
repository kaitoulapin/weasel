//! Generated, typed C++ interface. Callback-based presentation remains in its
//! explicit synchronous ABI; this bridge has no manually dereferenced pointers.
use super::config::{WeaselConfig, open_frontend_config};
use super::operations::{
    active_session, engine_option, engine_service_state, engine_service_stop, policy_apply_inline,
    policy_load_notifications, policy_set_inline, schema_timeout, session_lookup, set_ascii_mode,
    tray_refresh_delayed,
};
use super::styles::create_session_styles;
use crate::SessionStyles;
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

    #[repr(i32)]
    enum WeaselServiceState {
        Stopped,
        Ready,
        DeployerRunning,
        Failed = 4,
    }

    unsafe extern "C++" {
        include!("weasel_style_bridge.h");
        #[namespace = "weasel::style_data"]
        type Style = weasel_core::Style;
    }
    extern "Rust" {
        type SessionStyles;
        fn create_session_styles() -> Box<SessionStyles>;
        fn base_snapshot(self: &SessionStyles) -> Style;
        fn capture_base(self: &mut SessionStyles, style: &Style);
        fn style_snapshot(self: &mut SessionStyles, id: u32) -> Style;
        fn active_snapshot(self: &SessionStyles, id: u32) -> Style;
        fn style_ids(self: &SessionStyles) -> Vec<u32>;
        fn erase_client_style(self: &mut SessionStyles, id: u32);
        fn clear_client_styles(self: &mut SessionStyles);
        fn set_client_capability(self: &mut SessionStyles, id: u32, enabled: bool);
        unsafe fn prepare_client_style(
            self: &mut SessionStyles,
            registry: &WeaselSessionRegistry,
            id: u32,
        ) -> bool;
        unsafe fn base_layer_config(
            self: &mut SessionStyles,
            config: &WeaselConfig,
            layer: i32,
            name: &[u8],
            palette: &[u32],
        ) -> bool;
        unsafe fn refresh_client_style(
            self: &mut SessionStyles,
            presentation: &mut WeaselPresentation,
            policy: &mut WeaselEnginePolicy,
            engine: &WeaselEngine,
            registry: &mut WeaselSessionRegistry,
            id: u32,
            created: bool,
            palette: &[u32],
            intermediate: &mut Style,
            applied: &mut bool,
        ) -> bool;
        unsafe fn schema_client_style(
            self: &mut SessionStyles,
            presentation: &WeaselPresentation,
            policy: &mut WeaselEnginePolicy,
            engine: &WeaselEngine,
            id: u32,
            schema: &[u8],
            palette: &[u32],
            intermediate: &mut Style,
        ) -> bool;
        unsafe fn inline_client_style(
            self: &mut SessionStyles,
            policy: &mut WeaselEnginePolicy,
            engine: &WeaselEngine,
            session: usize,
            id: u32,
            force: bool,
        );
        type WeaselEngine;
        type WeaselSessionRegistry;
        type WeaselEnginePolicy;
        type WeaselPresentation;
        type WeaselConfig<'a>;

        /// The native owner must outlive the handle and serialize access.
        unsafe fn open_frontend_config<'a>(engine: &'a WeaselEngine) -> Box<WeaselConfig<'a>>;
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
        fn string(self: &WeaselConfig, key: &[u8], buffer: &mut [u8]) -> bool;
    }
}
