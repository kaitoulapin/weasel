#![deny(unsafe_op_in_unsafe_fn)]

pub mod archive;
mod ffi;
mod language;

#[cfg(feature = "localization")]
pub mod localization;
mod style;

pub use language::{UiLanguage, resolve_ui_language};
pub use style::{ColorFormat, parse_color};
