use std::{
    ffi::{CString, c_char},
    io,
    marker::PhantomData,
    rc::Rc,
    sync::atomic::{AtomicBool, Ordering},
};

// The Xmake final executable links the official WinSparkle SDK import library.
// A Rust static archive does not independently choose this SDK's location.
unsafe extern "C" {
    fn win_sparkle_set_registry_path(path: *const c_char);
    fn win_sparkle_set_langid(langid: u16);
    fn win_sparkle_set_appcast_url(url: *const c_char);
    fn win_sparkle_init();
    fn win_sparkle_cleanup();
    fn win_sparkle_check_update_with_ui();
}

/// One WinSparkle initialization on the desktop thread. Its C API copies
/// configuration strings and cannot change language once initialized.
pub struct Updates {
    language: u16,
    _thread: PhantomData<Rc<()>>,
}

static INITIALIZED: AtomicBool = AtomicBool::new(false);

impl Updates {
    pub fn new(language: u16, manual_feed: Option<&[u8]>) -> io::Result<Self> {
        if INITIALIZED.swap(true, Ordering::AcqRel) {
            return Err(io::Error::other("WinSparkle is already initialized"));
        }
        // SAFETY: static NUL-terminated registry path. The application owns
        // the only SDK instance, created and dropped on the desktop thread.
        unsafe {
            win_sparkle_set_registry_path(c"Software\\Rime\\Weasel\\Updates".as_ptr());
            win_sparkle_set_langid(language);
        }
        if let Some(feed) = manual_feed {
            set_feed(feed);
        }
        // SAFETY: WinSparkle configured above; one successful initialization.
        unsafe { win_sparkle_init() };
        Ok(Self {
            language,
            _thread: PhantomData,
        })
    }

    pub fn language(&self) -> u16 {
        self.language
    }

    pub fn check(&self, manual_feed: Option<&[u8]>) {
        if let Some(feed) = manual_feed {
            set_feed(feed);
        }
        // SAFETY: this guard owns the initialized SDK.
        unsafe { win_sparkle_check_update_with_ui() };
    }
}

fn set_feed(feed: &[u8]) {
    if let Ok(url) = CString::new(feed) {
        // SAFETY: SDK copies this terminated URL during the call.
        unsafe { win_sparkle_set_appcast_url(url.as_ptr()) };
    }
}

impl Drop for Updates {
    fn drop(&mut self) {
        // SAFETY: exactly balances the initialization on the owning thread.
        unsafe { win_sparkle_cleanup() };
        INITIALIZED.store(false, Ordering::Release);
    }
}
