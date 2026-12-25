//! Select style layers and icon references using API-owned configuration.
//! Native code only applies layers to its renderer and resolves Win32 paths.
use std::ffi::{CStr, CString};

use rime_api::{Config, RuntimeRef};

use crate::SessionEngine;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum Layer {
    Base,
    Schema,
    Colors,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub(crate) enum Icon {
    Native,
    Ascii,
    Full,
    Half,
}

fn read<'a>(config: &Config<'_>, key: &CStr, buffer: &'a mut [u8; 256]) -> Option<&'a CStr> {
    // Keep the historical 255-byte read limit and a spare terminator.
    buffer.fill(0);
    if !config.string_into(key, &mut buffer[..255]).unwrap_or(false) {
        return None;
    }
    CStr::from_bytes_until_nul(buffer).ok()
}

pub(crate) fn open_frontend(
    runtime: RuntimeRef<'_>,
    rabbit_available: bool,
) -> rime_api::errors::Result<Option<Config<'_>>> {
    // librime may return an empty configuration handle for a missing file.
    // A compiled Rabbit config inherits the upstream version field.
    if rabbit_available
        && let Some(config) = runtime.open_config_cstr(c"rabbit")?
        && weasel_config::frontend_deploy::rabbit_version_valid(
            config.string("rabbit_config_version")?.as_deref(),
            config.string("config_version")?.as_deref(),
        )
    {
        return Ok(Some(config));
    }
    runtime.open_config_cstr(c"weasel")
}

fn color_key(dark: bool) -> &'static CStr {
    if dark {
        c"style/color_scheme_dark"
    } else {
        c"style/color_scheme"
    }
}

pub(crate) fn base(
    config: &Config<'_>,
    dark: bool,
    mut apply: impl FnMut(&Config<'_>, Layer, &CStr) -> bool,
) -> bool {
    if !apply(config, Layer::Base, c"") {
        return false;
    }
    let mut buffer = [0; 256];
    if dark && let Some(name) = read(config, color_key(true), &mut buffer) {
        return apply(config, Layer::Colors, name);
    }
    true
}

pub(crate) fn schema(
    engine: &SessionEngine,
    schema: &CStr,
    dark: bool,
    mut apply: impl FnMut(&Config<'_>, Layer, &CStr) -> bool,
    mut icon: impl FnMut(Icon, Option<&CStr>) -> bool,
) {
    let Some(runtime) = engine.runtime() else {
        return;
    };
    let Ok(Some(config)) = runtime.open_schema_cstr(schema) else {
        return;
    };
    if !apply(&config, Layer::Schema, c"") {
        return;
    }
    let mut buffer = [0; 256];
    if let Some(name) = read(&config, color_key(dark), &mut buffer) {
        let mut key = b"preset_color_schemes/".to_vec();
        key.extend_from_slice(name.to_bytes());
        let map = CString::new(key).expect("CStr has no interior NUL");
        if config.is_map_cstr(&map).unwrap_or(false) {
            if !apply(&config, Layer::Colors, name) {
                return;
            }
        } else if let Ok(Some(global)) = open_frontend(runtime, engine.rabbit_config_available())
            && !apply(&global, Layer::Colors, name)
        {
            return;
        }
    }
    for (kind, key, fallback) in [
        (Icon::Native, c"schema/icon", Some(c"schema/zhung_icon")),
        (Icon::Ascii, c"schema/ascii_icon", None),
        (Icon::Full, c"schema/full_icon", None),
        (Icon::Half, c"schema/half_icon", None),
    ] {
        let mut buffer = [0; 256];
        // A present but empty or nonexistent icon does not select the alias.
        let text = if config.string_into(key, &mut buffer[..255]).unwrap_or(false) {
            CStr::from_bytes_until_nul(&buffer).ok()
        } else if let Some(fallback) = fallback {
            // Match the native reader's same-buffer retry.
            if config
                .string_into(fallback, &mut buffer[..255])
                .unwrap_or(false)
            {
                CStr::from_bytes_until_nul(&buffer).ok()
            } else {
                None
            }
        } else {
            None
        };
        if !icon(kind, text) {
            return;
        }
    }
}
