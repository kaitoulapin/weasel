pub mod archive;
pub mod candidate_chrome;
pub mod candidate_frame;
pub mod candidate_label;
pub mod candidate_layout;
pub mod candidate_path;
pub mod candidate_position;
pub mod candidate_scene;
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
