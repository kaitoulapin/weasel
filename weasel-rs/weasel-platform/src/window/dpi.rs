//! Scoped DPI context changes must be reverted on the same thread.
use std::{marker::PhantomData, rc::Rc};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext,
};

pub(crate) struct DpiScope(DPI_AWARENESS_CONTEXT, PhantomData<Rc<()>>);

impl DpiScope {
    fn enter() -> Self {
        // SAFETY: the API changes only this thread and returns its previous context.
        Self(
            unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) },
            PhantomData,
        )
    }

    /// Panels keep the old best-effort policy on unsupported contexts.
    #[cfg(all(
        feature = "graphics",
        any(not(test), feature = "preview", feature = "independent-renderer")
    ))]
    pub(crate) fn new() -> Self {
        Self::enter()
    }

    /// The picker requires DPI-aware coordinates for capturing the desktop.
    #[cfg(feature = "desktop-picker")]
    pub(crate) fn try_new() -> std::io::Result<Self> {
        let guard = Self::enter();
        if guard.0.is_null() {
            Err(std::io::Error::last_os_error())
        } else {
            Ok(guard)
        }
    }
}

impl Drop for DpiScope {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the saved context belongs to the creating thread; the guard is !Send.
            unsafe { SetThreadDpiAwarenessContext(self.0) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::HiDpi::{
        AreDpiAwarenessContextsEqual, GetThreadDpiAwarenessContext,
    };

    #[test]
    fn nested_context_restores_original_thread() {
        std::thread::spawn(|| {
            // SAFETY: querying only the test thread's current DPI context.
            let current = || unsafe { GetThreadDpiAwarenessContext() };
            let equal = |a, b| {
                // SAFETY: values are Win32 DPI contexts obtained from the same thread.
                unsafe { AreDpiAwarenessContextsEqual(a, b) != 0 }
            };
            let before = current();
            let first = DpiScope::enter();
            assert!(!first.0.is_null());
            assert!(equal(current(), DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2));
            let second = DpiScope::enter();
            assert!(!second.0.is_null());
            assert!(equal(current(), DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2));
            drop(second);
            assert!(equal(current(), DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2));
            drop(first);
            assert!(equal(current(), before));
        })
        .join()
        .unwrap();
    }
}
