use std::ffi::{CString, c_char, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};

use crate::style::{ColorFormat, Config, Style, StyleValues};

include!(concat!(env!("OUT_DIR"), "/style_values.rs"));

type TextLookup = unsafe extern "C" fn(*mut c_void, *const c_char, *mut u8, usize) -> isize;
type NumberLookup = unsafe extern "C" fn(*mut c_void, *const c_char, *mut i32) -> u8;
type TextOutput = unsafe extern "C" fn(*mut c_void, usize, *const u16, usize) -> u8;

#[repr(C)]
pub struct RawConfig {
    context: *mut c_void,
    text: Option<TextLookup>,
    integer: Option<NumberLookup>,
    boolean: Option<NumberLookup>,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct WideView {
    data: *const u16,
    size: usize,
}

const TEXT_FIELDS: usize = 5;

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
    fn text<'a>(&self, key: &str, output: &'a mut [u8]) -> Option<&'a [u8]> {
        let function = self.text?;
        let length = with_native_key(key, |key| {
            // SAFETY: the callback borrows this buffer and key only until it
            // returns. It may write at most the supplied buffer length.
            unsafe { function(self.context, key, output.as_mut_ptr(), output.len()) }
        });
        output.get(..usize::try_from(length).ok()?)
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
/// Config and callbacks must remain valid throughout the call, with no
/// exceptions crossing the boundary. Values and text buffers are caller-owned.
/// The callback may read temporary text only during that callback.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_style_resolve(
    config: *const RawConfig,
    values: *mut RawValues,
    text: *const [WideView; TEXT_FIELDS],
    theme: *const u8,
    theme_size: usize,
    initialize: u8,
    colors_only: u8,
    output_context: *mut c_void,
    write_text: Option<TextOutput>,
) -> u8 {
    if config.is_null() || values.is_null() || theme_size > isize::MAX as usize {
        return 0;
    }
    let resolved = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: config is readable and values points to an initialized ABI
        // struct. Copy it before callbacks; we only write at the end.
        let (config, input) = unsafe { (&*config, values.read()) };
        let theme = if theme_size == 0 {
            &[]
        } else {
            if theme.is_null() {
                return false;
            }
            // SAFETY: a nonempty theme is caller-owned readable bytes.
            unsafe { std::slice::from_raw_parts(theme, theme_size) }
        };
        let mut style = Style {
            values: input.into(),
            ..Style::default()
        };
        if colors_only != 0 {
            if !crate::style::apply_colors(config, &mut style, theme) {
                return false;
            }
        } else {
            let Some(write_text) = write_text else {
                return false;
            };
            if text.is_null() {
                return false;
            }
            // SAFETY: the caller passes exactly five borrowed UTF-16 views.
            let text = unsafe { &*text };
            let fields = [
                &mut style.font_face,
                &mut style.label_font_face,
                &mut style.comment_font_face,
                &mut style.label_text_format,
                &mut style.mark_text,
            ];
            for (view, field) in text.iter().zip(fields) {
                if view.size == 0 {
                    continue;
                }
                if view.data.is_null() || view.size > isize::MAX as usize / size_of::<u16>() {
                    return false;
                }
                // SAFETY: each view contains readable UTF-16 until the call
                // completes. Copy code units before calling any writer.
                field
                    .extend_from_slice(unsafe { std::slice::from_raw_parts(view.data, view.size) });
            }
            crate::style::apply_style(config, &mut style, initialize != 0, theme);
            let fields = [
                &style.font_face,
                &style.label_font_face,
                &style.comment_font_face,
                &style.label_text_format,
                &style.mark_text,
            ];
            for (index, field) in fields.into_iter().enumerate() {
                // SAFETY: the output callback copies this buffer immediately.
                if unsafe { write_text(output_context, index, field.as_ptr(), field.len()) } == 0 {
                    return false;
                }
            }
        }
        // SAFETY: the caller owns the output cell. No other pointers into it
        // are used by Rust while publishing the resolved numeric values.
        unsafe { values.write((&style.values).into()) };
        true
    }));
    u8::from(resolved.unwrap_or(false))
}
