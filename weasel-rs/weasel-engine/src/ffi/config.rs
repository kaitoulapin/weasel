//! Typed configuration handles for the C++ style resolver.
use std::ffi::CStr;

use super::bridge::generated;
use crate::ConfigRead;
use crate::SessionEngine as WeaselEngine;

/// A configuration supplied by a scoped renderer or a native-owned Box.
/// The lifetime is retained instead of erasing it to 'static in Rust.
pub enum WeaselConfig<'a> {
    Borrowed(&'a dyn ConfigRead),
    Missing,
}

impl<'a> WeaselConfig<'a> {
    pub fn borrowed(config: &'a dyn ConfigRead) -> Self {
        Self::Borrowed(config)
    }

    pub(super) fn get(&self) -> Option<&dyn ConfigRead> {
        match self {
            Self::Borrowed(config) => Some(*config),
            Self::Missing => None,
        }
    }

    pub(super) fn exists(&self) -> bool {
        self.get().is_some()
    }

    pub(crate) fn independent_render_mode(&self) -> u8 {
        crate::RendererPreferences::from_config(self.get()).mode
    }
    pub(crate) fn renderer_priority(&self) -> u8 {
        crate::RendererPreferences::from_config(self.get()).priority
    }
    pub(crate) fn vello_requested(&self) -> bool {
        crate::RendererPreferences::from_config(self.get()).vello
    }
    pub(crate) fn vello_gpu_backend(&self) -> String {
        crate::RendererPreferences::from_config(self.get()).gpu
    }

    pub(super) fn integer(&self, key: &[u8]) -> generated::ConfigNumber {
        number(self.get().and_then(|config| {
            config
                .integer_cstr(CStr::from_bytes_with_nul(key).ok()?)
                .ok()
                .flatten()
        }))
    }

    pub(super) fn boolean(&self, key: &[u8]) -> generated::ConfigNumber {
        number(self.get().and_then(|config| {
            config
                .boolean_cstr(CStr::from_bytes_with_nul(key).ok()?)
                .ok()
                .flatten()
                .map(i32::from)
        }))
    }

    pub(super) fn string(&self, key: &[u8]) -> generated::ConfigText {
        let value = self.get().and_then(|config| {
            config
                .string(CStr::from_bytes_with_nul(key).ok()?.to_str().ok()?)
                .ok()
                .flatten()
        });
        generated::ConfigText {
            found: value.is_some(),
            value: value.unwrap_or_default(),
        }
    }
}

fn number(value: Option<i32>) -> generated::ConfigNumber {
    generated::ConfigNumber {
        found: value.is_some(),
        value: value.unwrap_or_default(),
    }
}

/// # Safety
/// C++ must drop the box before stopping its engine and serialize access to
/// the engine and configuration for the whole borrow.
pub(super) unsafe fn open_frontend_config<'a>(engine: &'a WeaselEngine) -> Box<WeaselConfig<'a>> {
    Box::new(
        engine
            .frontend_config()
            .map_or(WeaselConfig::Missing, |config| {
                WeaselConfig::borrowed(config)
            }),
    )
}

/// Native comparison fixture: refresh only the independent frontend, then
/// allow the C++ style oracle to read the new scoped snapshot.
/// # Safety
/// The fixture must exclusively own the engine and release all config views.
pub(super) unsafe fn reload_frontend_config_for_fixture(engine: &mut WeaselEngine) -> bool {
    engine.service_state() == crate::ServiceState::Ready && engine.deploy_frontend().is_ok()
}
