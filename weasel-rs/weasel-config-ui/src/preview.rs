//! GPUI integration for the safe native candidate preview.
use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::collections::BTreeMap;
use weasel_config::{ThemeEdit, color_keys};
use weasel_platform::preview::{NativePreview, PreviewScope};

pub(crate) fn hwnd(window: &Window) -> Result<isize, String> {
    match HasWindowHandle::window_handle(window)
        .map_err(|error| error.to_string())?
        .as_raw()
    {
        RawWindowHandle::Win32(handle) => Ok(handle.hwnd.get()),
        _ => Err("preview requires a Win32 window".into()),
    }
}

pub(crate) fn pick_desktop_color() -> Result<Option<u32>, String> {
    weasel_platform::preview::pick_desktop_color()
        .map_err(|_| crate::localization::tr("theme-pick-error"))
}

pub(crate) struct Preview(NativePreview);

impl Preview {
    pub(crate) fn new(window: &Window, owner: isize) -> Result<Self, String> {
        NativePreview::new(hwnd(window)?, owner)
            .map(Self)
            .map_err(|error| error.to_string())
    }

    pub(crate) fn update(
        &mut self,
        edit: &ThemeEdit,
        changes: &BTreeMap<String, String>,
        scope: PreviewScope,
    ) -> Result<Vec<u32>, String> {
        self.0
            .update(
                &edit.preview_yaml,
                &edit.id,
                changes,
                scope,
                color_keys().count(),
            )
            .map_err(|error| error.to_string())
    }
}

#[cfg(test)]
#[allow(unsafe_code, reason = "isolated native preview window test fixture")]
mod tests {
    use super::*;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_OVERLAPPED},
    };

    #[test]
    fn static_bridge_resolves_colors_and_global_style() {
        struct Owner(HWND);
        impl Drop for Owner {
            fn drop(&mut self) {
                // SAFETY: the test owns this hidden window on this thread.
                unsafe { DestroyWindow(self.0) };
            }
        }
        let class = "STATIC".encode_utf16().chain([0]).collect::<Vec<_>>();
        // SAFETY: the built-in static class name is NUL-terminated and the
        // window has no parent, menu, or creation data.
        let owner = Owner(unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                null(),
                WS_OVERLAPPED,
                100,
                200,
                640,
                480,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            )
        });
        assert!(!owner.0.is_null());
        let mut preview =
            NativePreview::new(owner.0 as isize, 0).expect("create static native preview");
        let yaml = "style:\n  font_face: Segoe UI\n  font_point: 14\n  color_scheme: light\n  layout:\n    type: horizontal\npreset_color_schemes:\n  light:\n    color_format: rgba\n    back_color: 0x112233FF\n    text_color: 0x000000FF\n";
        let colors = preview
            .update(
                yaml,
                "light",
                &BTreeMap::new(),
                PreviewScope::PresetColors,
                color_keys().count(),
            )
            .unwrap();
        assert_eq!(colors[0], 0xff332211);
        let changes = BTreeMap::from([("style/layout/border".to_owned(), "3".to_owned())]);
        let colors = preview
            .update(
                yaml,
                "light",
                &changes,
                PreviewScope::GlobalStyle,
                color_keys().count(),
            )
            .unwrap();
        assert_eq!(colors[0], 0xff332211);
    }
}
