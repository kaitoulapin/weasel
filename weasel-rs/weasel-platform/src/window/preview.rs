//! Native candidate preview and Rust desktop picker.
use std::fmt;
use weasel_core::{
    Style,
    candidate::frame::{FrameContent, FrameStatus},
};
mod host;

pub struct PreviewRequest {
    pub style: Style,
    pub content: FrameContent,
    pub status: FrameStatus,
    pub vello: bool,
    pub gpu: String,
}

#[derive(Debug)]
pub enum PreviewError {
    WrongThread,
    CreateFailed,
    ResolveFailed,
    PickerFailed,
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
        }
    }
}

impl std::error::Error for PreviewError {}

pub use crate::system::theme::system_palette;

#[inline]
pub fn pick_desktop_color() -> Result<Option<u32>, PreviewError> {
    crate::desktop_picker::pick().map_err(|_| PreviewError::PickerFailed)
}

pub struct NativePreview(host::Host);

impl NativePreview {
    pub fn new(window: isize, owner: isize) -> Result<Self, PreviewError> {
        host::Host::new(window, owner).map(Self)
    }
    pub fn update(&mut self, request: PreviewRequest) -> Result<(), PreviewError> {
        self.0.update(request)
    }
}
