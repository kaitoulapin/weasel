//! Narrow ABI to the native candidate-window preview.
use std::{
    collections::BTreeMap,
    ffi::{CString, c_char, c_void},
    marker::PhantomData,
    ptr::NonNull,
    rc::Rc,
};

use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use weasel_config::{ThemeEdit, color_keys};

type Update = unsafe extern "C" fn(
    *mut c_void,
    *const c_char,
    *const c_char,
    *const *const c_char,
    *const *const c_char,
    usize,
    *mut u32,
    usize,
) -> i32;

// All five symbols are linked by Xmake into the settings executable.
unsafe extern "C" {
    fn weasel_preview_create(editor: isize, owner: isize) -> *mut c_void;
    fn weasel_preview_update(
        handle: *mut c_void,
        yaml: *const c_char,
        preset: *const c_char,
        keys: *const *const c_char,
        values: *const *const c_char,
        count: usize,
        resolved: *mut u32,
        capacity: usize,
    ) -> i32;
    fn weasel_preview_update_style(
        handle: *mut c_void,
        yaml: *const c_char,
        preset: *const c_char,
        keys: *const *const c_char,
        values: *const *const c_char,
        count: usize,
        resolved: *mut u32,
        capacity: usize,
    ) -> i32;
    fn weasel_preview_destroy(handle: *mut c_void);
    fn weasel_preview_pick_color(result: *mut u32) -> i32;
}

pub(crate) fn hwnd(window: &Window) -> Result<isize, String> {
    match HasWindowHandle::window_handle(window)
        .map_err(|error| error.to_string())?
        .as_raw()
    {
        RawWindowHandle::Win32(handle) => Ok(handle.hwnd.get()),
        _ => Err("preview requires a Win32 window".into()),
    }
}

/// Run a cancellable native desktop picker on a background thread. Its desktop
/// snapshot is local to the modal picker and is never saved or returned.
pub(crate) fn pick_desktop_color() -> Result<Option<u32>, String> {
    let mut result = 0;
    // SAFETY: result is writable for the entire call.
    match unsafe { weasel_preview_pick_color(&mut result) } {
        1 => Ok(Some(result)),
        0 => Ok(None),
        _ => Err(crate::localization::tr("theme-pick-error")),
    }
}

pub(crate) struct Preview {
    handle: NonNull<c_void>,
    // Creation, all rendering calls and destruction occur on the GPUI thread.
    _ui_thread: PhantomData<Rc<()>>,
}

impl Preview {
    pub(crate) fn new(window: &Window, owner: isize) -> Result<Self, String> {
        let window = hwnd(window)?;
        // SAFETY: both HWNDs originate from the live GPUI event thread.
        let handle = unsafe { weasel_preview_create(window, owner) };
        let handle = NonNull::new(handle).ok_or("could not create native candidate preview")?;
        Ok(Self {
            handle,
            _ui_thread: PhantomData,
        })
    }

    pub(crate) fn update(
        &mut self,
        edit: &ThemeEdit,
        changes: &BTreeMap<String, String>,
        global_style: bool,
    ) -> Result<Vec<u32>, String> {
        let c_string = |value: &str| CString::new(value).map_err(|error| error.to_string());
        let yaml = c_string(&edit.preview_yaml)?;
        let preset = c_string(&edit.id)?;
        let keys = changes
            .keys()
            .map(|key| c_string(key))
            .collect::<Result<Vec<_>, _>>()?;
        let values = changes
            .values()
            .map(|value| c_string(value))
            .collect::<Result<Vec<_>, _>>()?;
        let key_ptrs = keys.iter().map(|value| value.as_ptr()).collect::<Vec<_>>();
        let value_ptrs = values
            .iter()
            .map(|value| value.as_ptr())
            .collect::<Vec<_>>();
        let mut colors = vec![0; color_keys().count()];
        // SAFETY: the unique handle and all input strings/arrays stay alive
        // throughout the call. The bridge writes only the supplied color capacity.
        let update: Update = if global_style {
            weasel_preview_update_style
        } else {
            weasel_preview_update
        };
        let ok = unsafe {
            update(
                self.handle.as_ptr(),
                yaml.as_ptr(),
                preset.as_ptr(),
                key_ptrs.as_ptr(),
                value_ptrs.as_ptr(),
                key_ptrs.len(),
                colors.as_mut_ptr(),
                colors.len(),
            )
        };
        if ok == 0 {
            Err("native candidate preview could not resolve this theme".into())
        } else {
            Ok(colors)
        }
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        // SAFETY: this unique owner destroys the live opaque handle exactly once.
        unsafe { weasel_preview_destroy(self.handle.as_ptr()) };
    }
}

#[cfg(test)]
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
        // SAFETY: both creation and destruction occur on this test thread.
        let handle = unsafe { weasel_preview_create(owner.0 as isize, 0) };
        let preview = Preview {
            handle: NonNull::new(handle).expect("create static native preview"),
            _ui_thread: PhantomData,
        };
        let yaml = c"style:\n  font_face: Segoe UI\n  font_point: 14\n  color_scheme: light\n  layout:\n    type: horizontal\npreset_color_schemes:\n  light:\n    color_format: rgba\n    back_color: 0x112233FF\n    text_color: 0x000000FF\n";
        let mut resolved = vec![0; color_keys().count()];
        let keys = [c"style/layout/border".as_ptr()];
        let values = [c"3".as_ptr()];
        // SAFETY: the preview owns its handle; all input buffers, key/value
        // arrays and the output buffer are valid for the duration of both calls.
        let (color_ok, style_ok) = unsafe {
            (
                weasel_preview_update(
                    preview.handle.as_ptr(),
                    yaml.as_ptr(),
                    c"light".as_ptr(),
                    null(),
                    null(),
                    0,
                    resolved.as_mut_ptr(),
                    resolved.len(),
                ),
                weasel_preview_update_style(
                    preview.handle.as_ptr(),
                    yaml.as_ptr(),
                    c"light".as_ptr(),
                    keys.as_ptr(),
                    values.as_ptr(),
                    keys.len(),
                    resolved.as_mut_ptr(),
                    resolved.len(),
                ),
            )
        };
        assert_ne!(color_ok, 0);
        assert_ne!(style_ok, 0);
        assert_eq!(resolved[0], 0xff332211);
        // A null sample output is rejected without opening a desktop picker.
        // SAFETY: the native API explicitly checks null before dereferencing.
        assert_eq!(unsafe { weasel_preview_pick_color(null_mut()) }, -1);
    }
}
