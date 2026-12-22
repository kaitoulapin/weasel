//! Narrow ABI to the native candidate-window preview.
use std::{
    collections::BTreeMap,
    ffi::{CString, c_char, c_void},
    marker::PhantomData,
    ptr::NonNull,
    rc::Rc,
    sync::OnceLock,
};

use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use weasel_config::{ThemeEdit, color_keys};

type Create = unsafe extern "C" fn(isize, isize) -> *mut c_void;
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
type Destroy = unsafe extern "C" fn(*mut c_void);
type PickColor = unsafe extern "C" fn(*mut u32) -> i32;

struct Bridge {
    _library: libloading::Library,
    create: Create,
    update: Update,
    update_style: Update,
    destroy: Destroy,
    pick_color: PickColor,
}

fn bridge() -> Result<&'static Bridge, String> {
    // The registered native window class contains a DLL procedure address.
    // Keep its library loaded for the lifetime of the UI process.
    static BRIDGE: OnceLock<Result<Bridge, String>> = OnceLock::new();
    BRIDGE
        .get_or_init(|| {
            let path = std::env::current_exe()
                .map_err(|error| error.to_string())?
                .with_file_name("weasel-theme-preview.dll");
            // SAFETY: load only the packaged bridge beside this executable, not
            // an arbitrary DLL from the current directory or search path.
            let library =
                unsafe { libloading::Library::new(path) }.map_err(|error| error.to_string())?;
            // SAFETY: these fixed signatures correspond to the native bridge's C ABI.
            let create = *unsafe { library.get::<Create>(b"weasel_preview_create\0") }
                .map_err(|error| error.to_string())?;
            // SAFETY: same ABI contract; the library is retained in Bridge.
            let update = *unsafe { library.get::<Update>(b"weasel_preview_update\0") }
                .map_err(|error| error.to_string())?;
            // SAFETY: the style update has the same signature and accepts only global style keys.
            let update_style = *unsafe { library.get::<Update>(b"weasel_preview_update_style\0") }
                .map_err(|error| error.to_string())?;
            // SAFETY: the destroy symbol accepts the opaque handle from create.
            let destroy = *unsafe { library.get::<Destroy>(b"weasel_preview_destroy\0") }
                .map_err(|error| error.to_string())?;
            // SAFETY: this function accepts a writable u32 and returns a status.
            let pick_color = *unsafe { library.get::<PickColor>(b"weasel_preview_pick_color\0") }
                .map_err(|error| error.to_string())?;
            Ok(Bridge {
                _library: library,
                create,
                update,
                update_style,
                destroy,
                pick_color,
            })
        })
        .as_ref()
        .map_err(Clone::clone)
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
    // SAFETY: result is writable and bridge stays loaded for the entire call.
    match unsafe { (bridge()?.pick_color)(&mut result) } {
        1 => Ok(Some(result)),
        0 => Ok(None),
        _ => Err(crate::localization::tr("theme-pick-error")),
    }
}

pub(crate) struct Preview {
    bridge: &'static Bridge,
    handle: NonNull<c_void>,
    // Creation, all rendering calls and destruction occur on the GPUI thread.
    _ui_thread: PhantomData<Rc<()>>,
}

impl Preview {
    pub(crate) fn new(window: &Window, owner: isize) -> Result<Self, String> {
        let bridge = bridge()?;
        let window = hwnd(window)?;
        // SAFETY: both HWNDs originate from the live GPUI event thread.
        let handle = unsafe { (bridge.create)(window, owner) };
        let handle = NonNull::new(handle).ok_or("could not create native candidate preview")?;
        Ok(Self {
            bridge,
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
        let update = if global_style {
            self.bridge.update_style
        } else {
            self.bridge.update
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
        unsafe { (self.bridge.destroy)(self.handle.as_ptr()) };
    }
}
