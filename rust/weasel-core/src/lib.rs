pub mod archive;
#[allow(
    unsafe_code,
    reason = "native ABI boundary; keep foreign pointer access here"
)]
mod ffi;
mod language;

#[cfg(feature = "localization")]
pub mod localization;
mod style;

#[cfg(feature = "native-localization")]
pub use ffi::localization::{NativeMessage, native_text};
pub use language::{UiLanguage, resolve_ui_language};
pub use style::{ColorFormat, Style, parse_color};
