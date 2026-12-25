pub mod archive;
pub mod candidate;
pub mod render_backend;
/// Compile-time Win32 group icon identifiers shared with C++ and RC.
pub mod icon_ids {
    include!(concat!(env!("OUT_DIR"), "/icon_ids.rs"));
}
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
