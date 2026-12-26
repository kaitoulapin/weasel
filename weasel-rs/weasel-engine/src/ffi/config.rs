//! Typed configuration handles for the C++ style resolver.
use std::ffi::CStr;

use super::bridge::generated;
use crate::SessionEngine as WeaselEngine;
use rime_api::Config;

/// A configuration supplied by a scoped renderer or a native-owned Box.
/// The lifetime is retained instead of erasing it to 'static in Rust.
pub enum WeaselConfig<'a> {
    Owned(Config<'a>),
    Borrowed(&'a Config<'a>),
    Missing,
}

impl<'a> WeaselConfig<'a> {
    pub fn borrowed(config: &'a Config<'a>) -> Self {
        Self::Borrowed(config)
    }

    pub(super) fn get(&self) -> Option<&Config<'a>> {
        match self {
            Self::Owned(config) => Some(config),
            Self::Borrowed(config) => Some(config),
            Self::Missing => None,
        }
    }

    pub(super) fn exists(&self) -> bool {
        self.get().is_some()
    }

    fn rabbit_config(&self) -> Option<&Config<'a>> {
        let config = self.get()?;
        weasel_config::frontend_deploy::rabbit_version_valid(
            config
                .string("rabbit_config_version")
                .ok()
                .flatten()
                .as_deref(),
            config.string("config_version").ok().flatten().as_deref(),
        )
        .then_some(config)
    }

    // A normal release must not advertise independent rendering to a TIP,
    // even when an experimental user patch survives a downgrade.
    #[cfg(not(feature = "independent-rendering"))]
    pub(crate) fn independent_render_mode(&self) -> u8 {
        0
    }

    #[cfg(feature = "independent-rendering")]
    pub(crate) fn independent_render_mode(&self) -> u8 {
        use weasel_core::render_backend::{
            D2dDevicePreference, DISABLE_RENDER_FALLBACK_KEY, INDEPENDENT_RENDERING_KEY,
            RenderBackend, VelloGpuBackend, independent_render_mode, independent_rendering,
        };
        let Some(config) = self.rabbit_config() else {
            return 0;
        };
        if !independent_rendering(
            config
                .string(INDEPENDENT_RENDERING_KEY)
                .ok()
                .flatten()
                .as_deref(),
        ) {
            return 0;
        }
        independent_render_mode(
            RenderBackend::from_config(config.string(RenderBackend::KEY).ok().flatten().as_deref()),
            VelloGpuBackend::from_config(Some(&self.vello_gpu_backend())),
            D2dDevicePreference::from_config(
                config
                    .string(D2dDevicePreference::KEY)
                    .ok()
                    .flatten()
                    .as_deref(),
            ),
            independent_rendering(
                config
                    .string(DISABLE_RENDER_FALLBACK_KEY)
                    .ok()
                    .flatten()
                    .as_deref(),
            ),
        )
    }
    pub(crate) fn renderer_priority(&self) -> u8 {
        use weasel_core::render_backend::RendererPriority;
        let value = self
            .rabbit_config()
            .and_then(|config| config.string(RendererPriority::KEY).ok().flatten());
        RendererPriority::from_config(value.as_deref()) as u8
    }

    pub(super) fn vello_requested(&self) -> bool {
        use weasel_core::render_backend::RenderBackend;
        let value = self
            .rabbit_config()
            .and_then(|config| config.string(RenderBackend::KEY).ok().flatten());
        RenderBackend::from_config(value.as_deref()) == RenderBackend::Vello
    }

    pub(super) fn vello_gpu_backend(&self) -> String {
        use weasel_core::render_backend::VelloGpuBackend;
        let value = self
            .rabbit_config()
            .and_then(|config| config.string(VelloGpuBackend::KEY).ok().flatten());
        VelloGpuBackend::from_config(value.as_deref())
            .as_config()
            .into()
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

    pub(super) fn string(&self, key: &[u8], buffer: &mut [u8]) -> bool {
        if buffer.is_empty() {
            return false;
        }
        self.get().is_some_and(|config| {
            CStr::from_bytes_with_nul(key)
                .is_ok_and(|key| config.string_into(key, buffer).unwrap_or(false))
        })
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
    let config = engine.runtime().and_then(|runtime| {
        crate::presentation::theme::open_frontend(runtime, engine.rabbit_config_available())
            .ok()
            .flatten()
    });
    Box::new(config.map_or(WeaselConfig::Missing, WeaselConfig::Owned))
}
