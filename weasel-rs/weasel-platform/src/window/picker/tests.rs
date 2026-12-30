use super::*;
static WINDOW_TESTS: std::sync::Mutex<()> = std::sync::Mutex::new(());
use windows::Win32::Graphics::Gdi::SetPixel;
use windows_sys::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_QUIT};

fn fixture() -> Picker {
    let bounds = Bounds {
        x: -20,
        y: -10,
        width: 8,
        height: 8,
    };
    let screen = ScreenDc::new().unwrap();
    let source = Snapshot::new(&screen, bounds.width, bounds.height).unwrap();
    // SAFETY: the fixture owns its selected bitmap; modify only this memory image.
    let color = unsafe { SetPixel(source.dc.0, 2, 3, COLORREF(0x00332211)) };
    assert_ne!(color.0, CLR_INVALID);
    let snapshot = Snapshot::new(&screen, bounds.width, bounds.height).unwrap();
    snapshot
        .copy_from(
            source.dc.0,
            Bounds {
                x: 0,
                y: 0,
                ..bounds
            },
        )
        .unwrap();
    drop(source);
    Picker {
        bounds,
        snapshot,
        picked: Cell::new(None),
    }
}

#[test]
fn virtual_screen_offsets_and_abgr_match_legacy() {
    let bounds = Bounds {
        x: -1920,
        y: -1080,
        width: 3840,
        height: 2160,
    };
    assert_eq!(bounds.relative(POINT { x: -1920, y: -1080 }), Some((0, 0)));
    assert_eq!(
        bounds.relative(POINT { x: 1919, y: 1079 }),
        Some((3839, 2159))
    );
    assert_eq!(bounds.relative(POINT { x: 1920, y: 0 }), None);
    assert_eq!(bounds.relative(POINT { x: -1921, y: 0 }), None);
    assert_eq!(bounds.relative(POINT { x: i32::MAX, y: 0 }), None);
    assert_eq!(color_to_abgr(COLORREF(0x00332211)), Some(0xff332211));
    assert_eq!(color_to_abgr(COLORREF(CLR_INVALID)), None);
}

#[test]
fn hidden_window_samples_memory_and_keeps_lifetime_until_button_up() {
    let _serial = WINDOW_TESTS
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    std::thread::spawn(|| {
        let _dpi = DpiScope::try_new().unwrap();
        let picker = fixture();
        let window = OwnedWindow::create(picker.bounds.spec(), picker).unwrap();
        let hwnd = window.context().hwnd();
        window.handler().sample(POINT { x: -18, y: -7 });
        assert_eq!(window.handler().picked.get(), Some(0xff332211));
        assert!(!window.context().hwnd().is_null());
        // SAFETY: sends only an integer-only message to the hidden fixture on this thread.
        unsafe {
            SendMessageW(hwnd, WM_LBUTTONUP, 0, 0);
        }
        assert!(window.context().hwnd().is_null());
        assert_eq!(window.handler().picked.get(), Some(0xff332211));
        assert!(window.run_nested().unwrap());
    })
    .join()
    .unwrap();
}

#[test]
fn cancellation_and_repeated_window_creation_are_safe() {
    let _serial = WINDOW_TESTS
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    std::thread::spawn(|| {
        let _dpi = DpiScope::try_new().unwrap();
        for message in [WM_KEYDOWN, WM_ACTIVATE, WM_RBUTTONUP, WM_CLOSE] {
            for _ in 0..4 {
                let picker = fixture();
                let window = OwnedWindow::create(picker.bounds.spec(), picker).unwrap();
                let hwnd = window.context().hwnd();
                if message == WM_KEYDOWN || message == WM_ACTIVATE {
                    window.handler().sample(POINT { x: -18, y: -7 });
                    assert!(window.handler().picked.get().is_some());
                }
                let wparam = if message == WM_KEYDOWN {
                    usize::from(VK_ESCAPE)
                } else {
                    0
                };
                // SAFETY: the destination is our hidden window and these messages contain no pointers.
                unsafe {
                    SendMessageW(hwnd, message, wparam, 0);
                }
                assert!(window.context().hwnd().is_null());
                assert_eq!(window.handler().picked.get(), None);
            }
        }
    })
    .join()
    .unwrap();
}

#[test]
fn nested_picker_does_not_consume_outer_quit() {
    let _serial = WINDOW_TESTS
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        MSG, PM_REMOVE, PeekMessageW, PostQuitMessage,
    };
    std::thread::spawn(|| {
        let picker = fixture();
        let window = OwnedWindow::create(picker.bounds.spec(), picker).unwrap();
        // SAFETY: WM_QUIT is posted to this isolated test thread's own message queue.
        unsafe {
            PostQuitMessage(23);
        }
        assert!(!window.run_nested().unwrap());
        let mut msg = MSG::default();
        // SAFETY: the message output is valid and only this test thread's queue is read.
        let received =
            unsafe { PeekMessageW(&mut msg, std::ptr::null_mut(), WM_QUIT, WM_QUIT, PM_REMOVE) };
        assert_ne!(received, 0);
        assert_eq!(msg.wParam, 23);
    })
    .join()
    .unwrap();
}

#[test]
fn window_drop_releases_snapshot_resources_and_restores_dpi() {
    use windows::Win32::Graphics::Gdi::GdiFlush;
    use windows_sys::Win32::{
        System::Threading::{GR_GDIOBJECTS, GetCurrentProcess, GetGuiResources},
        UI::HiDpi::{AreDpiAwarenessContextsEqual, GetThreadDpiAwarenessContext},
    };
    let _serial = WINDOW_TESTS
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    std::thread::spawn(|| {
        // SAFETY: read current thread's DPI context before acquiring a guard.
        let original = unsafe { GetThreadDpiAwarenessContext() };
        let _dpi = DpiScope::try_new().unwrap();
        let round = || {
            let picker = fixture();
            let window = OwnedWindow::create(picker.bounds.spec(), picker).unwrap();
            let weak = window.weak_context();
            drop(window);
            assert!(weak.upgrade().is_none(), "HWND kept the picker alive");
            // SAFETY: flush this test thread's GDI batch before counting objects.
            let _ = unsafe { GdiFlush() };
        };
        let count = || {
            // SAFETY: read GDI resources owned by the current process.
            unsafe { GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS) }
        };
        // Warm up Windows class and GDI caches. GetObjectType on a deleted
        // handle is not a reliable leak test because GDI may cache the handle.
        for _ in 0..8 {
            round();
        }
        let before = count();
        for _ in 0..64 {
            round();
        }
        let after = count();
        assert!(
            after <= before,
            "steady-state GDI resources grew: {before} -> {after}"
        );
        drop(_dpi);
        // SAFETY: compare the current DPI context with the original saved context.
        let restored =
            unsafe { AreDpiAwarenessContextsEqual(original, GetThreadDpiAwarenessContext()) };
        assert_ne!(restored, 0);
    })
    .join()
    .unwrap();
}
#[cfg(feature = "preview")]
#[test]
fn preview_window_thread_check_is_native_and_read_only() {
    let _serial = WINDOW_TESTS
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let picker = fixture();
    let window = OwnedWindow::create(picker.bounds.spec(), picker).unwrap();
    let hwnd = window.context().hwnd() as isize;
    assert!(crate::window::is_current_thread_window(hwnd));
    assert!(
        !std::thread::spawn(move || crate::window::is_current_thread_window(hwnd))
            .join()
            .unwrap()
    );
    assert!(!crate::window::is_current_thread_window(0));
}

#[test]
fn class_collision_rejects_a_different_handler_without_disturbing_window() {
    struct Other;
    impl Handler for Other {
        fn message(
            &self,
            _window: &Context<Self>,
            message: u32,
            _wparam: WPARAM,
            _lparam: LPARAM,
        ) -> Option<LRESULT> {
            (message == 0x8000).then_some(42)
        }
    }
    let _serial = WINDOW_TESTS
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let picker = fixture();
    let bounds = picker.bounds;
    let window = OwnedWindow::create(bounds.spec(), picker).unwrap();
    assert!(OwnedWindow::create(bounds.spec(), Other).is_err());
    assert!(!window.context().hwnd().is_null());
}
