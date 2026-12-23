//! Native candidate preview and desktop picker ABI.
use std::{
    collections::BTreeMap,
    ffi::{CString, c_char, c_void},
    marker::PhantomData,
    ptr::NonNull,
    rc::Rc,
};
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

// Imported symbols are linked by the actual consumer. Inline wrappers keep
// native references out of unrelated workspace members when features unify.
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

#[inline]
pub fn pick_desktop_color() -> Result<Option<u32>, String> {
    let mut result = 0;
    // SAFETY: result is writable for the entire call.
    match unsafe { weasel_preview_pick_color(&mut result) } {
        1 => Ok(Some(result)),
        0 => Ok(None),
        _ => Err("native desktop color picker failed".into()),
    }
}

pub struct NativePreview {
    handle: NonNull<c_void>,
    // Creation, all rendering calls and destruction occur on the GPUI thread.
    _ui_thread: PhantomData<Rc<()>>,
}

impl NativePreview {
    #[inline]
    pub fn new(window: isize, owner: isize) -> Result<Self, String> {
        use windows_sys::Win32::{
            System::Threading::GetCurrentThreadId,
            UI::WindowsAndMessaging::GetWindowThreadProcessId,
        };
        // SAFETY: HWND is an opaque OS handle, not a pointer dereferenced by Rust.
        // Restrict subclass installation to windows on the calling UI thread.
        if window == 0
            || unsafe { GetWindowThreadProcessId(window as _, std::ptr::null_mut()) }
                != unsafe { GetCurrentThreadId() }
        {
            return Err("preview requires a window on the current thread".into());
        }
        // SAFETY: native bridge validates the opaque HWND and catches exceptions.
        let handle = unsafe { weasel_preview_create(window, owner) };
        let handle = NonNull::new(handle).ok_or("could not create native candidate preview")?;
        Ok(Self {
            handle,
            _ui_thread: PhantomData,
        })
    }

    #[inline]
    pub fn update(
        &mut self,
        yaml: &str,
        preset: &str,
        changes: &BTreeMap<String, String>,
        global_style: bool,
        color_count: usize,
    ) -> Result<Vec<u32>, String> {
        let c_string = |value: &str| CString::new(value).map_err(|error| error.to_string());
        let yaml = c_string(yaml)?;
        let preset = c_string(preset)?;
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
        let mut colors = vec![0; color_count];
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

impl Drop for NativePreview {
    #[inline]
    fn drop(&mut self) {
        // SAFETY: this unique owner destroys the live opaque handle exactly once.
        unsafe { weasel_preview_destroy(self.handle.as_ptr()) };
    }
}
