//! Native Vulkan WSI transparency capability and compositor pixel probes.
use super::*;

/// Probe native Vulkan WSI on the actual adapter and popup styles. A surface
/// that only advertises opaque alpha cannot replace per-pixel composition.
#[test]
#[ignore = "requires a Windows Vulkan-capable adapter"]
fn vulkan_native_popup_capabilities() {
    use std::num::NonZeroIsize;
    use wgpu::rwh::{RawDisplayHandle, RawWindowHandle, Win32WindowHandle, WindowsDisplayHandle};
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        display: None,
        backends: wgpu::Backends::VULKAN,
        flags: wgpu::InstanceFlags::from_build_config(),
        memory_budget_thresholds: Default::default(),
        backend_options: Default::default(),
    });
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let adapters = rt.block_on(instance.enumerate_adapters(wgpu::Backends::VULKAN));
    assert!(!adapters.is_empty(), "Vulkan adapter unavailable");
    for (name, style) in [
        ("ordinary", WS_EX_NOACTIVATE),
        (
            "candidate",
            WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST,
        ),
    ] {
        let window = create_window(style, 0, 128, 64);
        let mut raw = Win32WindowHandle::new(NonZeroIsize::new(window.0 as isize).unwrap());
        // SAFETY: borrow process module identity; no reference is transferred.
        raw.hinstance = NonZeroIsize::new(unsafe {
            windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null())
        } as isize);
        // SAFETY: local hidden fixture HWND outlives this surface. This calls
        // public wgpu WSI only, not HAL or a native swapchain override.
        let surface = unsafe {
            instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                raw_display_handle: Some(RawDisplayHandle::Windows(WindowsDisplayHandle::new())),
                raw_window_handle: RawWindowHandle::Win32(raw),
            })
        }
        .expect("Win32 Vulkan test surface");
        for adapter in &adapters {
            let caps = surface.get_capabilities(adapter);
            println!(
                "VULKAN_POPUP {name} adapter={:?} formats={:?} alpha={:?} modes={:?} ext_win32={}",
                adapter.get_info().name,
                caps.formats,
                caps.alpha_modes,
                caps.present_modes,
                adapter
                    .features()
                    .contains(wgpu::Features::VULKAN_EXTERNAL_MEMORY_WIN32)
            );
        }
    }
}

/// Inherit is not a promise of alpha blending. Probe it with a known
/// background and three different frame alpha values on real Win32 HWNDs.
#[test]
#[ignore = "interactive Windows compositor alpha probe"]
fn vulkan_inherit_alpha_probe() {
    use std::num::NonZeroIsize;
    use wgpu::rwh::{RawDisplayHandle, RawWindowHandle, Win32WindowHandle, WindowsDisplayHandle};
    use windows_sys::Win32::{
        Graphics::Dwm::{DwmExtendFrameIntoClientArea, DwmFlush},
        UI::Controls::MARGINS,
    };
    // SAFETY: set only this test thread's DPI context, restored by the guard.
    let previous =
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    assert!(!previous.is_null());
    struct RestoreDpi(DPI_AWARENESS_CONTEXT);
    impl Drop for RestoreDpi {
        fn drop(&mut self) {
            // SAFETY: restore the previous DPI context on the same thread.
            unsafe {
                SetThreadDpiAwarenessContext(self.0);
            }
        }
    }
    let _dpi = RestoreDpi(previous);
    assert!(
        // SAFETY: read-only foreground query; never attempt to unlock the desktop.
        !unsafe { GetForegroundWindow() }.is_null(),
        "interactive desktop unavailable"
    );
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        display: None,
        backends: wgpu::Backends::VULKAN,
        flags: wgpu::InstanceFlags::from_build_config(),
        memory_budget_thresholds: Default::default(),
        backend_options: Default::default(),
    });
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let base = create_window(WS_EX_TOPMOST | WS_EX_NOACTIVATE, 0, 256, 128);
    // SAFETY: only show our isolated background window, without activating it.
    unsafe {
        ShowWindow(base.0, SW_SHOWNA);
        DwmFlush();
    }
    pump();
    thread::sleep(Duration::from_millis(150));
    let background = pixel(80, 70);
    assert_ne!(background, u32::MAX);
    for (name, style, glass) in [
        ("ordinary", WS_EX_NOACTIVATE | WS_EX_TOPMOST, false),
        ("glass", WS_EX_NOACTIVATE | WS_EX_TOPMOST, true),
        (
            "candidate",
            WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST,
            false,
        ),
        (
            "candidate-glass",
            WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST,
            true,
        ),
    ] {
        let window = create_window(style, 0, 128, 64);
        if glass {
            let margins = MARGINS {
                cxLeftWidth: -1,
                cxRightWidth: -1,
                cyTopHeight: -1,
                cyBottomHeight: -1,
            };
            // SAFETY: our own test HWND and valid, synchronous margin structure.
            let hr = unsafe { DwmExtendFrameIntoClientArea(window.0, &margins) };
            if hr < 0 {
                println!("VULKAN_ALPHA {name} glass hr={hr:#x}");
                continue;
            }
        }
        let mut raw = Win32WindowHandle::new(NonZeroIsize::new(window.0 as isize).unwrap());
        // SAFETY: borrowed process module identity and fixture HWND outlive the surface.
        raw.hinstance = NonZeroIsize::new(unsafe {
            windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null())
        } as isize);
        // SAFETY: the hidden fixture HWND and borrowed module outlive this public wgpu surface.
        let surface = unsafe {
            instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                raw_display_handle: Some(RawDisplayHandle::Windows(WindowsDisplayHandle::new())),
                raw_window_handle: RawWindowHandle::Win32(raw),
            })
        }
        .unwrap();
        let adapter = rt
            .block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                compatible_surface: Some(&surface),
                ..Default::default()
            }))
            .unwrap();
        let caps = surface.get_capabilities(&adapter);
        if !caps
            .alpha_modes
            .contains(&wgpu::CompositeAlphaMode::Inherit)
        {
            continue;
        }
        let (device, queue) = rt
            .block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
            .unwrap();
        surface.configure(
            &device,
            &wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                format: wgpu::TextureFormat::Bgra8Unorm,
                color_space: wgpu::SurfaceColorSpace::Auto,
                width: 128,
                height: 64,
                present_mode: wgpu::PresentMode::Fifo,
                desired_maximum_frame_latency: 2,
                alpha_mode: wgpu::CompositeAlphaMode::Inherit,
                view_formats: vec![],
            },
        );
        // SAFETY: only show our fixture popup; it cannot acquire focus.
        unsafe {
            ShowWindow(window.0, SW_SHOWNA);
        }
        let mut colors = Vec::new();
        for color in [
            wgpu::Color::TRANSPARENT,
            wgpu::Color {
                r: 0.5,
                g: 0.0,
                b: 0.0,
                a: 0.5,
            },
            wgpu::Color::GREEN,
        ] {
            for _ in 0..3 {
                let frame = match surface.get_current_texture() {
                    wgpu::CurrentSurfaceTexture::Success(f)
                    | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
                    status => panic!("surface acquisition: {status:?}"),
                };
                let view = frame.texture.create_view(&Default::default());
                let mut encoder = device.create_command_encoder(&Default::default());
                {
                    let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &view,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(color),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        ..Default::default()
                    });
                }
                queue.submit([encoder.finish()]);
                queue.present(frame);
                pump();
                // SAFETY: DWM flush synchronizes presentation, no pixel readback of GPU data.
                unsafe {
                    DwmFlush();
                }
            }
            thread::sleep(Duration::from_millis(100));
            colors.push(pixel(80, 70));
        }
        // Compare fully-transparent, half-alpha red and opaque green against
        // actual background. COLORREF uses R,G,B byte order.
        let channel = |c: u32, shift: u32| (c >> shift) & 255;
        let blend = ((128 + channel(background, 0) / 2).min(255))
            | (channel(background, 8) / 2) << 8
            | (channel(background, 16) / 2) << 16;
        let okay = similar(colors[0], background)
            && similar(colors[1], blend)
            && similar(colors[2], 0x00ff00);
        println!(
            "VULKAN_ALPHA {name} bg={background:06x} transparent={:06x} half={:06x} opaque={:06x} expected_half={blend:06x} alpha_ok={okay}",
            colors[0], colors[1], colors[2]
        );
        drop(surface);
        // SAFETY: hide only the live test-owned HWND after the surface is dropped.
        unsafe {
            ShowWindow(window.0, SW_HIDE);
        }
        pump();
    }
}
