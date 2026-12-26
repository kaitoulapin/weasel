//! Resolve dynamic system colors with a supplied immutable ABGR palette.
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
    fn text<'a>(&self, key: &str, buffer: &'a mut [u8]) -> Option<&'a [u8]> {
        let raw = self.config.text(key, buffer)?;
        let len = raw.len();
        let reference = key.starts_with("preset_color_schemes/") && key.ends_with("_color");
        let index = reference
            .then(|| SYSTEM_COLORS.iter().position(|name| name.as_bytes() == raw))
            .flatten();
        if let Some(index) = index {
            let prefix = key.rsplit_once('/')?.0;
            let mut format_buffer = [0; 7];
            let format = ColorFormat::from_config(
                self.config
                    .text(&format!("{prefix}/color_format"), &mut format_buffer),
            );
            let color = self.palette[index];
            let value = match format {
                ColorFormat::Abgr => color,
                ColorFormat::Argb => color.swap_bytes().rotate_right(8),
                ColorFormat::Rgba => color.swap_bytes(),
            };
            let literal = format!("0x{value:08X}");
            if buffer.len() <= literal.len() {
                return None;
            }
            buffer[..literal.len()].copy_from_slice(literal.as_bytes());
            Some(&buffer[..literal.len()])
        } else {
            Some(&buffer[..len])
        }
    }
    fn integer(&self, key: &str) -> Option<i32> {
        self.config.integer(key)
    }
    fn boolean(&self, key: &str) -> Option<bool> {
        self.config.boolean(key)
    }
}
