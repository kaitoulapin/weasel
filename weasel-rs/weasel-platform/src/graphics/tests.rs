use super::*;

#[test]
fn direct2d_debug_layer_matches_build_profile() {
    #[cfg(debug_assertions)]
    assert_eq!(D2D_FACTORY_OPTIONS.debugLevel, D2D1_DEBUG_LEVEL_INFORMATION);
    #[cfg(not(debug_assertions))]
    assert_eq!(D2D_FACTORY_OPTIONS.debugLevel, D2D1_DEBUG_LEVEL_NONE);
}

#[cfg(feature = "vello-base")]
#[test]
#[ignore = "requires an interactive Windows GPU with DX12 and Vulkan; run separately"]
fn actual_presentations_report_the_selected_api_and_fallback() {
    use super::bridge::{Rect, RenderInputs};
    use crate::render_diagnostics::{self, DrawingDevice, RenderStatusKind};
    use std::{
        thread,
        time::{Duration, Instant},
    };
    use weasel_core::{
        Style,
        candidate::scene::{DrawCommand, DrawKind, RenderScene, TextDirection},
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_POPUP};

    let _sta = crate::process::Sta::new().expect("COM STA");
    let root = tempfile::tempdir().unwrap();
    let session = crate::process::session_id().unwrap();
    let _diagnostics = render_diagnostics::start(root.path(), session).unwrap();
    let class: Vec<u16> = "STATIC".encode_utf16().chain([0]).collect();
    // SAFETY: this test creates a hidden, thread-owned system-class window.
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            std::ptr::null(),
            WS_POPUP,
            0,
            0,
            128,
            64,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        )
    };
    assert!(!hwnd.is_null());
    struct TestWindow(windows_sys::Win32::Foundation::HWND);
    impl Drop for TestWindow {
        fn drop(&mut self) {
            // SAFETY: the test owns the live HWND on its creating thread.
            unsafe { DestroyWindow(self.0) };
        }
    }
    let _host = TestWindow(hwnd);
    let mut shared = new_shared_graphics();
    assert_eq!(shared.ensure(), 0);
    let mut window = new_window_graphics();
    assert_eq!(window.rebuild(&shared, hwnd as isize, 128, 64, 0), 0);
    let mut text = new_text_graphics();
    text.set_factory(&shared);
    let scene = RenderScene {
        direction: TextDirection::Horizontal,
        commands: vec![DrawCommand {
            kind: DrawKind::Fill,
            color: 0xff_336699,
            rect: Rect {
                left: 0,
                top: 0,
                right: 128,
                bottom: 64,
            },
            ..Default::default()
        }],
    };
    let style = Style::default();
    let inputs = RenderInputs {
        preedit: 0,
        label: 0,
        candidate: 0,
        comment: 0,
        shadow_x: 0,
        shadow_y: 0,
        blur_radius: 0.0,
    };
    let draw = |window: &mut WindowGraphics, text: &TextGraphics| {
        // SAFETY: the scene has no borrowed native text formats, and the
        // test retains its graphics resources on the owning thread.
        let outcome = unsafe { window.draw_scene(text, &scene, &style, &inputs) };
        assert!(outcome.hr >= 0, "present failed: {:#x}", outcome.hr);
    };
    let wait = |expected: &[RenderStatusKind]| {
        let deadline = Instant::now() + Duration::from_secs(4);
        loop {
            if let Some(status) = render_diagnostics::read(root.path(), session).unwrap()
                && expected.contains(&status.kind)
            {
                println!("verified {}", status.kind.as_str());
                return status;
            }
            assert!(Instant::now() < deadline, "expected {expected:?}");
            thread::sleep(Duration::from_millis(10));
        }
    };

    set_vello_requested(false, "auto");
    draw(&mut window, &text);
    assert_eq!(
        wait(&[RenderStatusKind::Direct2d]).drawing_device,
        Some(DrawingDevice::Warp)
    );

    set_vello_requested(true, "dx12");
    draw(&mut window, &text);
    let dx12 = wait(&[
        RenderStatusKind::VelloDx12Composition,
        RenderStatusKind::VelloDx12Readback,
    ]);
    assert_eq!(
        dx12.drawing_device,
        window.vello.as_ref().unwrap().drawing_device()
    );

    set_vello_requested(true, "vulkan");
    draw(&mut window, &text);
    let vulkan = wait(&[RenderStatusKind::VelloVulkanReadback]);
    assert_eq!(
        vulkan.drawing_device,
        window.vello.as_ref().unwrap().drawing_device()
    );

    // An absent DirectWrite factory cannot render via Vello. The same
    // geometry-only frame succeeds with D2D and reports the actual fallback.
    set_vello_requested(true, "vulkan");
    draw(&mut window, &new_text_graphics());
    let fallback = wait(&[RenderStatusKind::Direct2dFallback]);
    assert!(fallback.detail.contains("Missing DirectWrite factory"));
    assert_eq!(fallback.drawing_device, Some(DrawingDevice::Warp));
    set_vello_requested(false, "auto");
    draw(&mut window, &text);
    wait(&[RenderStatusKind::Direct2d]);
}
#[test]
fn empty_owners_are_idempotent_and_reject_invalid_window() {
    let mut shared = new_shared_graphics();
    let mut window = new_window_graphics();
    assert_eq!(shared.handles().direct3d, 0);
    assert_eq!(window.handles().context, 0);
    assert_eq!(window.rebuild(&shared, 0, 100, 100, 0), E_INVALIDARG.0);
    assert_eq!(window.resize(100, 100), E_POINTER.0);
    window.clear();
    window.clear();
    shared.reset();
    shared.reset();
    assert!(!window.begin_draw());
}
