#![forbid(unsafe_code)]

mod color;
mod palette;
mod resolve;

#[cfg(test)]
mod tests;

pub use color::{ColorFormat, parse_color};
pub use palette::PaletteConfig;
pub use resolve::{Config, apply_colors, apply_style};

pub use crate::ffi::style_bridge::generated::{Style, StyleValues};

impl Default for Style {
    fn default() -> Self {
        Self {
            values: StyleValues::default(),
            font_face: Vec::new(),
            label_font_face: Vec::new(),
            comment_font_face: Vec::new(),
            label_text_format: "%s.".encode_utf16().collect(),
            mark_text: Vec::new(),
            current_zhung_icon: Vec::new(),
            current_ascii_icon: Vec::new(),
            current_half_icon: Vec::new(),
            current_full_icon: Vec::new(),
            client_caps: 0,
        }
    }
}

include!(concat!(env!("OUT_DIR"), "/style_archive.rs"));
