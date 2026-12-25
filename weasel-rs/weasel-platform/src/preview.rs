//! Native candidate preview and Rust desktop picker.
use std::{collections::BTreeMap, ffi::NulError, fmt};
mod config;
mod host;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PreviewScope {
    #[default]
    PresetColors,
    GlobalStyle,
}

#[derive(Debug)]
pub enum PreviewError {
    WrongThread,
    CreateFailed,
    ResolveFailed,
    PickerFailed,
    InvalidString(NulError),
}

impl fmt::Display for PreviewError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongThread => f.write_str("preview requires a window on the current thread"),
            Self::CreateFailed => f.write_str("could not create native candidate preview"),
            Self::ResolveFailed => {
                f.write_str("native candidate preview could not resolve this theme")
            }
            Self::PickerFailed => f.write_str("native desktop color picker failed"),
            Self::InvalidString(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for PreviewError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidString(error) => Some(error),
            _ => None,
        }
    }
}

impl From<NulError> for PreviewError {
    fn from(error: NulError) -> Self {
        Self::InvalidString(error)
    }
}

#[inline]
pub fn pick_desktop_color() -> Result<Option<u32>, PreviewError> {
    crate::desktop_picker::pick().map_err(|_| PreviewError::PickerFailed)
}

pub struct NativePreview(host::Host);

impl NativePreview {
    pub fn new(window: isize, owner: isize) -> Result<Self, PreviewError> {
        host::Host::new(window, owner).map(Self)
    }
    pub fn update(
        &mut self,
        yaml: &str,
        preset: &str,
        changes: &BTreeMap<String, String>,
        scope: PreviewScope,
        color_count: usize,
    ) -> Result<Vec<u32>, PreviewError> {
        self.0
            .update(config::resolve(yaml, preset, changes, scope, color_count)?)
    }
}
