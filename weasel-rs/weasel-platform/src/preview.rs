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

pub fn system_palette() -> [u32; 9] {
    use windows::UI::ViewManagement::{UIColorType, UISettings};
    use windows_sys::Win32::Graphics::Gdi::{
        COLOR_HIGHLIGHT, COLOR_WINDOW, COLOR_WINDOWTEXT, GetSysColor,
    };
    let settings = UISettings::new().ok();
    let kinds = [
        UIColorType::Accent,
        UIColorType::AccentLight1,
        UIColorType::AccentLight2,
        UIColorType::AccentLight3,
        UIColorType::AccentDark1,
        UIColorType::AccentDark2,
        UIColorType::AccentDark3,
        UIColorType::Foreground,
        UIColorType::Background,
    ];
    std::array::from_fn(|i| {
        settings
            .as_ref()
            .and_then(|s| s.GetColorValue(kinds[i]).ok())
            .map_or_else(
                || {
                    // SAFETY: system color query does not borrow any application object.
                    0xff000000
                        | unsafe {
                            GetSysColor(match i {
                                7 => COLOR_WINDOWTEXT,
                                8 => COLOR_WINDOW,
                                _ => COLOR_HIGHLIGHT,
                            })
                        }
                },
                |c| u32::from_le_bytes([c.R, c.G, c.B, c.A]),
            )
    })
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
    pub fn update(&mut self, request: PreviewRequest) -> Result<(), PreviewError> {
        self.0.update(request)
    }
}
