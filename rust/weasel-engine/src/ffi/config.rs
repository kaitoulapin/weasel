//! Typed configuration handles for the C++ style resolver.
use std::ffi::CStr;

use crate::SessionEngine as WeaselEngine;
use rime_api::Config;

#[cxx::bridge]
mod bridge {
    struct ConfigNumber {
        found: bool,
        value: i32,
    }

    extern "Rust" {
        type WeaselEngine;
        type WeaselConfig<'a>;

        /// The native owner must outlive the handle and serialize access.
        unsafe fn open_config<'a>(engine: &'a WeaselEngine, id: &[u8]) -> Box<WeaselConfig<'a>>;
        fn exists(self: &WeaselConfig) -> bool;
        fn integer(self: &WeaselConfig, key: &[u8]) -> ConfigNumber;
        fn boolean(self: &WeaselConfig, key: &[u8]) -> ConfigNumber;
        fn string(self: &WeaselConfig, key: &[u8], buffer: &mut [u8]) -> bool;
    }
}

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

    fn exists(&self) -> bool {
        self.get().is_some()
    }

    fn integer(&self, key: &[u8]) -> bridge::ConfigNumber {
        number(self.get().and_then(|config| {
            config
                .integer_cstr(CStr::from_bytes_with_nul(key).ok()?)
                .ok()
                .flatten()
        }))
    }

    fn boolean(&self, key: &[u8]) -> bridge::ConfigNumber {
        number(self.get().and_then(|config| {
            config
                .boolean_cstr(CStr::from_bytes_with_nul(key).ok()?)
                .ok()
                .flatten()
                .map(i32::from)
        }))
    }

    fn string(&self, key: &[u8], buffer: &mut [u8]) -> bool {
        if buffer.is_empty() {
            return false;
        }
        self.get().is_some_and(|config| {
            CStr::from_bytes_with_nul(key)
                .is_ok_and(|key| config.string_into(key, buffer).unwrap_or(false))
        })
    }
}

fn number(value: Option<i32>) -> bridge::ConfigNumber {
    bridge::ConfigNumber {
        found: value.is_some(),
        value: value.unwrap_or_default(),
    }
}

/// # Safety
/// C++ must drop the box before stopping its engine and serialize access to
/// the engine and configuration for the whole borrow.
unsafe fn open_config<'a>(engine: &'a WeaselEngine, id: &[u8]) -> Box<WeaselConfig<'a>> {
    let config = CStr::from_bytes_with_nul(id)
        .ok()
        .and_then(|id| engine.runtime()?.open_config_cstr(id).ok().flatten());
    Box::new(config.map_or(WeaselConfig::Missing, WeaselConfig::Owned))
}
