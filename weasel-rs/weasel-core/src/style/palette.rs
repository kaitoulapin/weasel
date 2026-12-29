//! Resolve dynamic system colors with a supplied immutable ABGR palette.
use std::borrow::Cow;

use super::{ColorFormat, Config};
use crate::theme::SYSTEM_COLORS;

pub struct PaletteConfig<'a, C> {
    config: &'a C,
    palette: [u32; 9],
}

impl<'a, C: Config> PaletteConfig<'a, C> {
    pub fn new(config: &'a C, palette: [u32; 9]) -> Self {
        Self { config, palette }
    }
}
impl<C: Config> Config for PaletteConfig<'_, C> {
    fn text(&self, key: &str) -> Option<Cow<'_, str>> {
        let raw = self.config.text(key)?;
        let reference = key.starts_with("preset_color_schemes/") && key.ends_with("_color");
        let index = reference
            .then(|| SYSTEM_COLORS.iter().position(|name| *name == raw.as_ref()))
            .flatten();
        if let Some(index) = index {
            let prefix = key.rsplit_once('/')?.0;
            let format = ColorFormat::from_config(
                self.config
                    .text(&format!("{prefix}/color_format"))
                    .as_deref()
                    .map(str::as_bytes),
            );
            let color = self.palette[index];
            let value = match format {
                ColorFormat::Abgr => color,
                ColorFormat::Argb => color.swap_bytes().rotate_right(8),
                ColorFormat::Rgba => color.swap_bytes(),
            };
            Some(Cow::Owned(format!("0x{value:08X}")))
        } else {
            Some(raw)
        }
    }
    fn integer(&self, key: &str) -> Option<i32> {
        self.config.integer(key)
    }
    fn boolean(&self, key: &str) -> Option<bool> {
        self.config.boolean(key)
    }
}
