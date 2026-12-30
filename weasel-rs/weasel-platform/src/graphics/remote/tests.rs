//! Two-process DirectComposition proof of concept, not connected to TSF.
use crate::graphics::*;
use std::{
    fs,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::Path,
    process::{Child, Command},
    thread,
    time::{Duration, Instant},
};
use weasel_core::candidate::{
    layout::Rect,
    scene::{DrawCommand, DrawKind},
};
use weasel_render::vello_backend::{GpuPresenter, Shadow, VelloGpu, VelloScene, wgpu};
use windows::Win32::Foundation::HANDLE;
use windows_sys::Win32::{
    Foundation::{DUPLICATE_SAME_ACCESS, DuplicateHandle},
    Graphics::Gdi::{GetDC, GetPixel, ReleaseDC},
    System::Threading::GetCurrentProcess,
    UI::{
        HiDpi::{
            DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            SetThreadDpiAwarenessContext,
        },
        WindowsAndMessaging::*,
    },
};
mod composition_swapchain;

const CHILD_TEST: &str = "graphics::remote::tests::renderer_child";
const TIMEOUT: Duration = Duration::from_secs(30);

struct Worker(Child);
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
struct TestWindow(windows_sys::Win32::Foundation::HWND);
impl Drop for TestWindow {
    fn drop(&mut self) {
        // SAFETY: the window belongs to this test thread.
        unsafe { DestroyWindow(self.0) };
    }
}
fn create_window(ex: u32, style: u32, width: i32, height: i32) -> TestWindow {
    let class: Vec<u16> = "STATIC".encode_utf16().chain([0]).collect();
    // SAFETY: class is a terminated system control name and all optional pointers are null.
    let hwnd = unsafe {
        CreateWindowExW(
            ex,
            class.as_ptr(),
            std::ptr::null(),
            WS_POPUP | style,
            40,
            40,
            width,
            height,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    assert!(
        !hwnd.is_null(),
        "CreateWindowExW: {}",
        std::io::Error::last_os_error()
    );
    TestWindow(hwnd)
}
fn pump() {
    // SAFETY: dispatch messages for the current test thread only.
    unsafe {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
fn until(mut condition: impl FnMut() -> bool, name: &str) {
    let deadline = Instant::now() + TIMEOUT;
    while !condition() {
        assert!(Instant::now() < deadline, "timed out: {name}");
        pump();
        thread::sleep(Duration::from_millis(20));
    }
}
fn publish(root: &Path, name: &str, value: &str) {
    let tmp = root.join(format!("{name}.tmp"));
    fs::write(&tmp, value).unwrap();
    fs::rename(tmp, root.join(name)).unwrap();
}
fn read(root: &Path, name: &str) -> String {
    until(|| root.join(name).is_file(), name);
    fs::read_to_string(root.join(name)).unwrap()
}
fn scene(width: u32, height: u32, phase: u32) -> VelloScene {
    let mut scene = VelloScene::default();
    let shadow = Shadow {
        offset_x: 0,
        offset_y: 0,
        blur: 0.0,
    };
    // Opaque and 50%-alpha halves, with a transparent margin around both.
    for (left, right, color) in [
        (
            8,
            width as i32 / 2,
            if phase % 2 == 1 {
                0xff_0000ff
            } else {
                0xff_ff0000
            },
        ),
        (width as i32 / 2, width as i32 - 8, 0x80_00ff00),
    ] {
        scene.geometry(
            &DrawCommand {
                kind: DrawKind::Fill,
                color,
                rect: Rect {
                    left,
                    top: 8,
                    right,
                    bottom: height as i32 - 8,
                },
                ..Default::default()
            },
            &shadow,
        );
    }
    scene
}
#[test]
#[ignore = "internal child of interactive two-process test"]
fn renderer_child() {
    let Some(path) = std::env::var_os("WEASEL_REMOTE_SURFACE_TEST") else {
        return;
    };
    let root = Path::new(&path);
    let token: usize = read(root, "handle").parse().unwrap();
    assert_ne!(token, 0);
    // SAFETY: parent duplicated this handle into this child process exactly once.
    let handle = unsafe { OwnedHandle::from_raw_handle(token as _) };
    if let Ok(driver) = std::env::var("WEASEL_REMOTE_D2D_DRIVER") {
        if driver == "composition" {
            composition_swapchain::child(root, &handle);
        } else {
            d2d_child(root, &handle, &driver);
        }
        return;
    }
    let mut gpu = VelloGpu::new(VelloGpuBackend::Dx12).unwrap();
    // SAFETY: handle is a valid DirectComposition surface, and outlives the surface.
    let surface = unsafe {
        gpu.instance()
            .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::SurfaceHandle(
                handle.as_raw_handle(),
            ))
    }
    .unwrap();
    let mut presenter = GpuPresenter::new(&gpu, surface, 128, 64).unwrap();
    for (phase, width, height) in [(1, 128, 64), (2, 192, 96), (3, 96, 48)] {
        read(root, &format!("draw-{phase}"));
        presenter
            .draw(&mut gpu, &scene(width, height, phase), width, height)
            .unwrap();
        publish(root, &format!("ready-{phase}"), "present submitted");
    }
    read(root, "stop");
}
fn spawn_worker(root: &Path, handle: &OwnedHandle, driver: Option<&str>) -> Worker {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", CHILD_TEST, "--ignored", "--nocapture"])
        .env("WEASEL_REMOTE_SURFACE_TEST", root)
        .env_remove("WEASEL_REMOTE_D2D_DRIVER");
    if let Some(driver) = driver {
        command.env("WEASEL_REMOTE_D2D_DRIVER", driver);
    }
    let worker = Worker(command.spawn().unwrap());
    let mut duplicate = std::ptr::null_mut();
    // SAFETY: source belongs to this process, child is live, output is writable.
    let ok = unsafe {
        DuplicateHandle(
            GetCurrentProcess(),
            handle.as_raw_handle(),
            worker.0.as_raw_handle(),
            &mut duplicate,
            0,
            0,
            DUPLICATE_SAME_ACCESS,
        )
    };
    assert_ne!(
        ok,
        0,
        "DuplicateHandle: {}",
        std::io::Error::last_os_error()
    );
    publish(root, "handle", &(duplicate as usize).to_string());
    worker
}
fn pixel(x: i32, y: i32) -> u32 {
    // SAFETY: desktop DC is acquired/released on this thread; sample lies inside our test window.
    unsafe {
        let dc = GetDC(std::ptr::null_mut());
        assert!(!dc.is_null());
        let color = GetPixel(dc, x, y);
        ReleaseDC(std::ptr::null_mut(), dc);
        color
    }
}
fn similar(actual: u32, expected: u32) -> bool {
    actual != u32::MAX
        && [0, 8, 16].into_iter().all(|shift| {
            let a = (actual >> shift) & 255;
            let b = (expected >> shift) & 255;
            a.abs_diff(b) <= 12
        })
}

#[test]
#[ignore = "interactive desktop GPU; briefly displays a non-activating test window"]
fn dx12_cross_process_surface_actual_pixels_resize_and_restart() {
    assert!(cross_process_surface_actual_pixels_resize_and_restart(None));
}

#[test]
#[ignore = "interactive desktop; tests forced hardware and WARP D3D11 composition"]
fn d2d_cross_process_surface_actual_pixels_resize_and_restart() {
    for driver in ["hardware", "warp"] {
        let capable = cross_process_surface_actual_pixels_resize_and_restart(Some(driver));
        println!("D2D {driver}: surface capability {capable}");
        if driver == "hardware" {
            assert!(capable, "hardware composition unavailable");
        }
    }
}
fn cross_process_surface_actual_pixels_resize_and_restart(driver: Option<&str>) -> bool {
    let _sta = crate::process::Sta::new().unwrap();
    struct DpiScope(DPI_AWARENESS_CONTEXT);
    impl Drop for DpiScope {
        fn drop(&mut self) {
            // SAFETY: restores the previous thread-local DPI awareness.
            unsafe { SetThreadDpiAwarenessContext(self.0) };
        }
    }
    // SAFETY: use physical screen coordinates regardless of the desktop DPI.
    let previous =
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    assert!(!previous.is_null());
    let _dpi = DpiScope(previous);
    let root = tempfile::tempdir().unwrap();
    let background = create_window(
        WS_EX_TOPMOST | WS_EX_NOACTIVATE,
        6, /* SS_WHITERECT */
        200,
        110,
    );
    let host = create_window(
        WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP,
        0,
        128,
        64,
    );
    // SAFETY: these windows are test-owned. Use no-activate to leave the user's focus alone.
    unsafe {
        ShowWindow(background.0, SW_SHOWNOACTIVATE);
    }
    pump();
    thread::sleep(Duration::from_millis(100));
    println!("white baseline sample: {:06x}", pixel(42, 42));
    until(|| similar(pixel(42, 42), 0xff_ffff), "white reference");
    // SAFETY: no rendering device is needed for a shared surface consumer.
    // The target, visual and window remain on the creating STA.
    let (composition, target, visual) = unsafe {
        let composition: IDCompositionDevice =
            DCompositionCreateDevice(None::<&IDXGIDevice>).unwrap();
        let target = composition.CreateTargetForHwnd(HWND(host.0), true).unwrap();
        let visual = composition.CreateVisual().unwrap();
        target.SetRoot(&visual).unwrap();
        composition.Commit().unwrap();
        (composition, target, visual)
    };
    for generation in 1..=2 {
        let work = root.path().join(generation.to_string());
        fs::create_dir(&work).unwrap();
        // SAFETY: the kernel creates a new non-inheritable surface handle; transfer read/write
        // rights only to the test child. OwnedHandle closes the original automatically.
        let handle = unsafe {
            let raw = DCompositionCreateSurfaceHandle(
                (COMPOSITIONOBJECT_READ | COMPOSITIONOBJECT_WRITE) as u32,
                None,
            )
            .unwrap();
            OwnedHandle::from_raw_handle(raw.0)
        };
        let mut worker = spawn_worker(&work, &handle, driver);
        if let Some(driver) = driver {
            let result = read(&work, "capability");
            println!("D2D {driver} generation {generation}: {result}");
            if result != "ready" {
                assert!(worker.0.wait().unwrap().success());
                return false;
            }
        }
        // SAFETY: the surface and handle live for this generation and are retained across commits.
        let surface = unsafe {
            let surface = composition
                .CreateSurfaceFromHandle(HANDLE(handle.as_raw_handle()))
                .unwrap();
            visual.SetContent(&surface).unwrap();
            composition.Commit().unwrap();
            ShowWindow(host.0, SW_SHOWNOACTIVATE);
            surface
        };
        let count = if driver == Some("composition") {
            composition_swapchain::FRAME_COUNT
        } else {
            3
        };
        let mut sampler = None;
        for phase in 1..=count {
            let (width, height) = composition_swapchain::extent(phase);
            let opaque = if phase % 2 == 1 { 0x0000ff } else { 0xff0000 };
            // SAFETY: resize only the test-owned presenter, without activation.
            let resized = unsafe {
                SetWindowPos(
                    host.0,
                    std::ptr::null_mut(),
                    0,
                    0,
                    width,
                    height,
                    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOZORDER,
                )
            };
            assert_ne!(resized, 0);
            publish(&work, &format!("draw-{phase}"), "");
            until(
                || {
                    assert!(
                        worker.0.try_wait().unwrap().is_none(),
                        "renderer exited prematurely"
                    );
                    work.join(format!("ready-{phase}")).exists()
                },
                "child present",
            );
            let right = 40 + width - 16;
            let bottom = 40 + height - 16;
            until(
                || {
                    similar(pixel(56, 56), opaque)
                        && similar(pixel(right, bottom), 0x7fff7f)
                        && similar(pixel(42, 42), 0xffffff)
                        && similar(pixel(40 + width + 2, 56), 0xffffff)
                        && (driver != Some("composition") || similar(pixel(50, 50), 0x00ff00))
                },
                "actual opaque, alpha and transparent pixels",
            );
            if driver == Some("composition") && phase == 1 {
                sampler = Some(composition_swapchain::FlashSampler::start());
            }
            if phase <= 3 || phase == count {
                println!(
                    "generation {generation}, phase {phase}, {width}x{height}: opaque={:06x}, alpha={:06x}, transparent={:06x}",
                    pixel(56, 56),
                    pixel(right, bottom),
                    pixel(42, 42)
                );
            }
        }
        if let Some(sampler) = sampler {
            sampler.finish();
        }
        if generation == 1 {
            worker.0.kill().unwrap();
            worker.0.wait().unwrap();
        } else {
            publish(&work, "stop", "");
            until(
                || worker.0.try_wait().unwrap().is_some(),
                "normal renderer exit",
            );
            assert!(worker.0.wait().unwrap().success());
        }
        // SAFETY: detach from DWM before dropping the shared surface; consumer survives producer exit.
        unsafe {
            visual.SetContent(None::<&windows::core::IUnknown>).unwrap();
            composition.Commit().unwrap();
        }
        drop(surface);
        until(
            || similar(pixel(56, 56), 0xffffff),
            "cleared presenter after worker exit",
        );
    }
    drop(target);
    true
}

#[cfg(feature = "independent-renderer")]
mod candidate;

/// Forced-driver capability experiment. No staging bitmap, CPU Map, pixel
/// sharing, or Vello initialization occurs in the producer.
fn d2d_child(root: &Path, handle: &OwnedHandle, driver: &str) {
    let _sta = crate::process::Sta::new().unwrap();
    let kind = match driver {
        "hardware" => D3D_DRIVER_TYPE_HARDWARE,
        "warp" => D3D_DRIVER_TYPE_WARP,
        _ => panic!("invalid driver"),
    };
    let initialized = (|| -> windows::core::Result<_> {
        let device = create_direct3d_device_for(kind)?;
        let dxgi = device.cast::<IDXGIDevice>()?;
        // SAFETY: producer owns the duplicated handle, device and native interfaces.
        unsafe {
            let adapter = dxgi.GetAdapter()?;
            let desc = adapter.GetDesc()?;
            println!(
                "forced {driver}: {}",
                String::from_utf16_lossy(&desc.Description).trim_end_matches('\0')
            );
            let factory = CreateDXGIFactory2::<IDXGIFactory2>(DXGI_CREATE_FACTORY_FLAGS(0))?
                .cast::<IDXGIFactoryMedia>()?;
            let description = DXGI_SWAP_CHAIN_DESC1 {
                Width: 128,
                Height: 64,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                BufferCount: 2,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                ..Default::default()
            };
            let chain = factory.CreateSwapChainForCompositionSurfaceHandle(
                &device,
                Some(HANDLE(handle.as_raw_handle())),
                &description,
                None::<&IDXGIOutput>,
            )?;
            let d2d_factory =
                D2D1CreateFactory::<ID2D1Factory2>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d2d = d2d_factory.CreateDevice(&dxgi)?;
            let base: &ID2D1Device = &d2d;
            let context = base.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let brush = context.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.,
                    g: 0.,
                    b: 0.,
                    a: 1.,
                },
                None,
            )?;
            Ok((chain, context, brush))
        }
    })();
    let (chain, context, brush) = match initialized {
        Ok(value) => value,
        Err(error) => {
            publish(
                root,
                "capability",
                &format!("unavailable HRESULT {:#x}: {error}", error.code().0),
            );
            return;
        }
    };
    publish(root, "capability", "ready");
    let mut extent = (128, 64);
    // No GPU readback; bitmap directly points at the swap chain backbuffer.
    let mut buffer = BackBuffer::attach(&context, &chain).unwrap();
    for (phase, width, height) in [(1, 128, 64), (2, 192, 96), (3, 96, 48)] {
        read(root, &format!("draw-{phase}"));
        if extent != (width, height) {
            // SAFETY: drawing has ended, and the buffer ref is dropped before resize.
            unsafe {
                context.SetTarget(None::<&ID2D1Image>);
            }
            drop(buffer);
            // SAFETY: no active drawing or backbuffer reference remains.
            unsafe {
                chain
                    .ResizeBuffers(
                        2,
                        width,
                        height,
                        DXGI_FORMAT_B8G8R8A8_UNORM,
                        DXGI_SWAP_CHAIN_FLAG(0),
                    )
                    .unwrap();
            }
            buffer = BackBuffer::attach(&context, &chain).unwrap();
            extent = (width, height);
        }
        // SAFETY: all D2D resources are owned by this STA, and the drawing pair
        // ends before the actual composition Present.
        unsafe {
            context.BeginDraw();
            context.Clear(None);
            brush.SetColor(&D2D1_COLOR_F {
                r: if phase % 2 == 1 { 1. } else { 0. },
                g: 0.,
                b: if phase % 2 == 1 { 0. } else { 1. },
                a: 1.,
            });
            context.FillRectangle(
                &D2D_RECT_F {
                    left: 8.,
                    top: 8.,
                    right: width as f32 / 2.,
                    bottom: height as f32 - 8.,
                },
                &brush,
            );
            brush.SetColor(&D2D1_COLOR_F {
                r: 0.,
                g: 1.,
                b: 0.,
                a: 0.5,
            });
            context.FillRectangle(
                &D2D_RECT_F {
                    left: width as f32 / 2.,
                    top: 8.,
                    right: width as f32 - 8.,
                    bottom: height as f32 - 8.,
                },
                &brush,
            );
            context.EndDraw(None, None).unwrap();
            chain.Present(0, DXGI_PRESENT(0)).ok().unwrap();
        }
        publish(root, &format!("ready-{phase}"), "present submitted");
    }
    read(root, "stop");
    // SAFETY: detach last buffer on the creating thread before destruction.
    unsafe {
        context.SetTarget(None::<&ID2D1Image>);
    }
    drop(buffer);
}

#[cfg(feature = "independent-renderer")]
mod vulkan_wsi;
