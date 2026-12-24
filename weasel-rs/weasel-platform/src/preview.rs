//! Native candidate preview and desktop picker ABI.
use std::{
    collections::BTreeMap,
    ffi::{CString, NulError},
    fmt,
    marker::PhantomData,
    rc::Rc,
};

#[allow(
    unsafe_code,
    reason = "CXX trusted native declarations; generated glue only"
)]
#[cxx::bridge(namespace = "weasel::native_preview")]
mod bridge {
    #[cxx_name = "change"]
    struct Change<'a> {
        key: &'a str,
        value: &'a str,
    }

    #[cxx_name = "pick_result"]
    struct PickResult {
        status: i32,
        color: u32,
    }

    unsafe extern "C++" {
        include!("preview.h");

        #[cxx_name = "preview_owner"]
        type Preview;
        fn on_ui_thread(window: isize) -> bool;
        fn create_preview(editor: isize, owner: isize) -> UniquePtr<Preview>;
        fn update(
            self: Pin<&mut Preview>,
            yaml: &str,
            preset: &str,
            changes: &[Change],
            global_style: bool,
            colors: &mut [u32],
        ) -> bool;
        fn pick_color() -> PickResult;
    }
}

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
    let result = bridge::pick_color();
    match result.status {
        1 => Ok(Some(result.color)),
        0 => Ok(None),
        _ => Err(PreviewError::PickerFailed),
    }
}

pub struct NativePreview {
    handle: cxx::UniquePtr<bridge::Preview>,
    // Creation, all rendering calls and destruction occur on the GPUI thread.
    _ui_thread: PhantomData<Rc<()>>,
}

impl NativePreview {
    #[inline]
    pub fn new(window: isize, owner: isize) -> Result<Self, PreviewError> {
        if !bridge::on_ui_thread(window) {
            return Err(PreviewError::WrongThread);
        }
        let handle = bridge::create_preview(window, owner);
        if handle.is_null() {
            return Err(PreviewError::CreateFailed);
        }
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
        scope: PreviewScope,
        color_count: usize,
    ) -> Result<Vec<u32>, PreviewError> {
        // Preserve the existing NUL-error semantics of the librime C API.
        for value in [yaml, preset].into_iter().chain(
            changes
                .iter()
                .flat_map(|(key, value)| [key.as_str(), value.as_str()]),
        ) {
            if value.as_bytes().contains(&0) {
                CString::new(value)?;
            }
        }
        let changes = changes
            .iter()
            .map(|(key, value)| bridge::Change { key, value })
            .collect::<Vec<_>>();
        let mut colors = vec![0; color_count];
        if self.handle.pin_mut().update(
            yaml,
            preset,
            &changes,
            scope == PreviewScope::GlobalStyle,
            &mut colors,
        ) {
            Ok(colors)
        } else {
            Err(PreviewError::ResolveFailed)
        }
    }
}
