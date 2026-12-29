use std::panic::{AssertUnwindSafe, catch_unwind};
use std::{
    borrow::Cow,
    ffi::{CString, c_char, c_void},
};

use crate::style::{ColorFormat, Config, Style};

type TextLookup = unsafe extern "C" fn(*mut c_void, *const c_char, *mut *const u8) -> isize;
type NumberLookup = unsafe extern "C" fn(*mut c_void, *const c_char, *mut i32) -> u8;

#[repr(C)]
pub struct RawConfig {
    context: *mut c_void,
    text: Option<TextLookup>,
    integer: Option<NumberLookup>,
    boolean: Option<NumberLookup>,
}

impl RawConfig {
    fn get_number(&self, function: Option<NumberLookup>, key: &str) -> Option<i32> {
        let function = function?;
        let mut result = 0;
        // SAFETY: the caller supplies callbacks valid for this synchronous
        // call. The key and the output cell live until the callback returns.
        let found = with_native_key(key, |key| unsafe {
            function(self.context, key, &mut result)
        });
        (found != 0).then_some(result)
    }
}

fn with_native_key<T>(key: &str, invoke: impl FnOnce(*const c_char) -> T) -> T {
    // Truncate at NUL like the original C-string lookup. Normal paths stay
    // on the stack; a long user-supplied theme name still works.
    let key = key.as_bytes().split(|b| *b == 0).next().unwrap_or_default();
    let mut local = [0u8; 320];
    if key.len() < local.len() {
        local[..key.len()].copy_from_slice(key);
        invoke(local.as_ptr().cast())
    } else {
        invoke(CString::new(key).expect("key was split at NUL").as_ptr())
    }
}

impl Config for RawConfig {
    fn text(&self, key: &str) -> Option<Cow<'_, str>> {
        let function = self.text?;
        let mut data = std::ptr::null();
        let length = with_native_key(key, |key| {
            // SAFETY: the callback supplies borrowed bytes valid until the next
            // callback. Copy them before invoking any other native operation.
            unsafe { function(self.context, key, &mut data) }
        });
        let length = usize::try_from(length).ok()?;
        if length == 0 {
            return Some(Cow::Borrowed(""));
        }
        if data.is_null() {
            return None;
        }
        // SAFETY: the callback contract supplies length readable bytes; isize
        // bounds the slice size, and no pointer escapes this method.
        let bytes = unsafe { std::slice::from_raw_parts(data, length) };
        String::from_utf8(bytes.to_vec()).ok().map(Cow::Owned)
    }

    fn integer(&self, key: &str) -> Option<i32> {
        self.get_number(self.integer, key)
    }

    fn boolean(&self, key: &str) -> Option<bool> {
        self.get_number(self.boolean, key).map(|v| v != 0)
    }
}

/// # Safety
/// Non-null buffers must be valid for the passed length or one output value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_style_parse_color(
    data: *const u8,
    size: usize,
    format: i32,
    result: *mut u32,
) -> u8 {
    if data.is_null() || result.is_null() || size > isize::MAX as usize {
        return 0;
    }
    let format = match format {
        0 => ColorFormat::Abgr,
        1 => ColorFormat::Argb,
        2 => ColorFormat::Rgba,
        _ => return 0,
    };
    // SAFETY: the caller supplies a readable buffer for this call.
    let data = unsafe { std::slice::from_raw_parts(data, size) };
    let Some(value) = crate::style::parse_color(data, format) else {
        return 0;
    };
    // SAFETY: the caller supplies one writable result cell, used after reading.
    unsafe { result.write(value) };
    1
}

/// # Safety
/// Config and its synchronous callbacks must remain valid; callbacks may not
/// unwind or retain buffers. Text is valid until the next config callback. The CXX style object is exclusively borrowed,
/// theme points to readable bytes (or is null for zero length).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_style_resolve(
    config: *const RawConfig,
    style: *mut Style,
    theme: *const u8,
    theme_size: usize,
    initialize: u8,
    colors_only: u8,
) -> u8 {
    if config.is_null() || style.is_null() || theme_size > isize::MAX as usize {
        return 0;
    }
    let resolved = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: the synchronous native caller retains both objects and
        // supplies the CXX-generated representation of Style.
        let (config, style) = unsafe { (&*config, &mut *style) };
        let theme = if theme_size == 0 {
            &[]
        } else {
            if theme.is_null() {
                return false;
            }
            // SAFETY: caller retains readable theme bytes for the call.
            unsafe { std::slice::from_raw_parts(theme, theme_size) }
        };
        // Apply to a detached snapshot and publish only on success, even if a
        // configuration lookup or a future resolver change fails mid-layer.
        let mut next = style.clone();
        if colors_only != 0 {
            if !crate::style::apply_colors(config, &mut next, theme) {
                return false;
            }
        } else {
            crate::style::apply_style(config, &mut next, initialize != 0, theme);
        }
        *style = next;
        true
    }));
    u8::from(resolved.unwrap_or(false))
}
