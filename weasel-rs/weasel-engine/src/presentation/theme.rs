//! Select style layers and icon references using API-owned configuration.
//! Native code only applies layers to its renderer and resolves Win32 paths.
use std::ffi::{CStr, CString};

use crate::ConfigRead;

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

fn read(config: &dyn ConfigRead, key: &CStr) -> Option<CString> {
    CString::new(config.string(key.to_str().ok()?).ok().flatten()?).ok()
}

fn color_key(dark: bool) -> &'static CStr {
    if dark {
        c"style/color_scheme_dark"
    } else {
        c"style/color_scheme"
    }
}

pub(crate) fn base(
    config: &dyn ConfigRead,
    dark: bool,
    mut apply: impl FnMut(&dyn ConfigRead, Layer, &CStr) -> bool,
) -> bool {
    if !apply(config, Layer::Base, c"") {
        return false;
    }
    if dark && let Some(name) = read(config, color_key(true)) {
        return apply(config, Layer::Colors, &name);
    }
    true
}

pub(crate) fn schema(
    engine: &SessionEngine,
    schema: &CStr,
    dark: bool,
    mut apply: impl FnMut(&dyn ConfigRead, Layer, &CStr) -> bool,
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
    if let Some(name) = read(&config, color_key(dark)) {
        let mut key = b"preset_color_schemes/".to_vec();
        key.extend_from_slice(name.to_bytes());
        let map = CString::new(key).expect("CStr has no interior NUL");
        if config.is_map_cstr(&map).unwrap_or(false) {
            if !apply(&config, Layer::Colors, &name) {
                return;
            }
        } else if let Some(global) = engine.frontend_config()
            && !apply(global, Layer::Colors, &name)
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
        // A present but empty or nonexistent icon does not select the alias.
        let text = read(&config, key).or_else(|| fallback.and_then(|key| read(&config, key)));
        if !icon(kind, text.as_deref()) {
            return;
        }
    }
}
