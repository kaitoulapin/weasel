//! Isolated Windows 11 Composition Swapchain API experiment. The consumer
//! attaches a persistent DComp surface; the producer reuses two GPU textures
//! only after the operating system reports their availability.
use super::*;
use windows::Win32::Graphics::CompositionSwapchain::*;
use windows_sys::Win32::{
    Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::Threading::WaitForMultipleObjects,
};

pub(super) const FRAME_COUNT: u32 = 120;

pub(super) fn extent(phase: u32) -> (i32, i32) {
    match phase % 3 {
        1 => (128, 64),
        2 => (192, 96),
        _ => (96, 48),
    }
}

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// Desktop sampling is test-only. Keep this sampler independent of the producer
/// and stop it before intentionally detaching the composition surface.
pub(super) struct FlashSampler {
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<(usize, usize, usize)>>,
}

impl FlashSampler {
    pub(super) fn start() -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let worker = thread::spawn(move || {
            // SAFETY: DPI awareness is local to this short-lived sampling thread.
            unsafe {
                SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            }
            let (mut samples, mut blank, mut other) = (0, 0, 0);
            while !flag.load(Ordering::Relaxed) {
                let sample = pixel(50, 50);
                samples += 1;
                if similar(sample, 0xffffff) {
                    blank += 1;
                } else if !similar(sample, 0x00ff00) {
                    other += 1;
                    if other <= 16 {
                        println!("unexpected marker sample {sample:08x} at sample {samples}");
                    }
                }
                thread::sleep(Duration::from_millis(1));
            }
            (samples, blank, other)
        });
        Self {
            stop,
            worker: Some(worker),
        }
    }
    pub(super) fn finish(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let (samples, blank, other) = self.worker.take().unwrap().join().unwrap();
        println!(
            "Composition Swapchain resize sampling: {samples} samples, {blank} blank, {other} other"
        );
        assert!(
            samples >= FRAME_COUNT as usize,
            "insufficient desktop samples"
        );
        assert_eq!(
            (blank, other),
            (0, 0),
            "candidate marker was lost or corrupted between presents"
        );
    }
}
impl Drop for FlashSampler {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct Buffer {
    bitmap: ID2D1Bitmap1,
    registered: IPresentationBuffer,
    available: OwnedHandle,
}

impl Buffer {
    fn new(
        device: &ID3D11Device,
        context: &ID2D1DeviceContext,
        manager: &IPresentationManager,
    ) -> windows::core::Result<Self> {
        // SAFETY: all graphics objects live on the producer STA. The textures
        // are GPU-only, premultiplied BGRA render targets with fixed capacity.
        unsafe {
            let mut texture = None;
            device.CreateTexture2D(
                &D3D11_TEXTURE2D_DESC {
                    Width: 192,
                    Height: 96,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: (D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE).0 as u32,
                    MiscFlags: (D3D11_RESOURCE_MISC_SHARED | D3D11_RESOURCE_MISC_SHARED_NTHANDLE).0
                        as u32,
                    CPUAccessFlags: 0,
                },
                None,
                Some(&mut texture),
            )?;
            let texture = texture.ok_or_else(|| Error::from_hresult(E_POINTER))?;
            let registered = manager.AddBufferFromResource(&texture)?;
            let bitmap = context.CreateBitmapFromDxgiSurface(
                &texture.cast::<IDXGISurface>()?,
                Some(&D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                    dpiX: 96.,
                    dpiY: 96.,
                    ..Default::default()
                }),
            )?;
            // The API transfers an event handle to the caller.
            let available = OwnedHandle::from_raw_handle(registered.GetAvailableEvent()?.0);
            Ok(Self {
                bitmap,
                registered,
                available,
            })
        }
    }
}

struct Producer {
    // Buffers, surface, manager and device are all confined to this STA.
    buffers: [Buffer; 2],
    lost: OwnedHandle,
    surface: IPresentationSurface,
    manager: IPresentationManager,
    context: ID2D1DeviceContext,
    brush: ID2D1SolidColorBrush,
    _device: ID3D11Device,
}

impl Producer {
    fn new(handle: &OwnedHandle) -> windows::core::Result<Self> {
        let mut device = None;
        // SAFETY: all output storage and COM handles remain valid during the calls.
        // Disable internal threading optimizations as required by the presentation API.
        unsafe {
            D3D11CreateDevice(
                None::<&IDXGIAdapter>,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT
                    | D3D11_CREATE_DEVICE_SINGLETHREADED
                    | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                None,
            )?;
            let device = device.ok_or_else(|| Error::from_hresult(E_POINTER))?;
            let dxgi = device.cast::<IDXGIDevice>()?;
            let desc = dxgi.GetAdapter()?.GetDesc()?;
            println!(
                "Composition Swapchain adapter: {}",
                String::from_utf16_lossy(&desc.Description).trim_end_matches('\0')
            );
            let factory: IPresentationFactory = CreatePresentationFactory(&device)?;
            if factory.IsPresentationSupported() == 0 {
                return Err(Error::from_hresult(windows::Win32::Foundation::E_NOTIMPL));
            }
            let manager = factory.CreatePresentationManager()?;
            let surface = manager.CreatePresentationSurface(HANDLE(handle.as_raw_handle()))?;
            surface.SetAlphaMode(DXGI_ALPHA_MODE_PREMULTIPLIED)?;
            surface.SetColorSpace(DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709)?;
            let lost = OwnedHandle::from_raw_handle(manager.GetLostEvent()?.0);
            let d2d_factory =
                D2D1CreateFactory::<ID2D1Factory2>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d2d = d2d_factory.CreateDevice(&dxgi)?;
            let base: &ID2D1Device = &d2d;
            let context = base.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let brush = context.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;
            let buffers = [
                Buffer::new(&device, &context, &manager)?,
                Buffer::new(&device, &context, &manager)?,
            ];
            Ok(Self {
                buffers,
                lost,
                surface,
                manager,
                context,
                brush,
                _device: device,
            })
        }
    }

    fn draw(&self, phase: u32) -> usize {
        let (width, height) = extent(phase);
        // Alternate deliberately, so every subsequent frame must reuse a
        // previously displayed texture. Lost-device events win over availability.
        let index = (phase as usize - 1) % self.buffers.len();
        let buffer = &self.buffers[index];
        let events = [self.lost.as_raw_handle(), buffer.available.as_raw_handle()];
        // SAFETY: both handles are valid, owned, and live for the bounded wait.
        let result =
            unsafe { WaitForMultipleObjects(events.len() as u32, events.as_ptr(), 0, 5000) };
        assert_ne!(result, WAIT_TIMEOUT, "buffer did not retire");
        assert_eq!(
            result,
            WAIT_OBJECT_0 + 1,
            "presentation lost or wait failed"
        );
        // SAFETY: availability was signaled and the registered buffer is not
        // submitted by any other producer. The D2D drawing pair is completed
        // before Present, and the target is detached before returning.
        unsafe {
            assert_ne!(buffer.registered.IsAvailable().unwrap(), 0);
            self.context.SetTarget(&buffer.bitmap);
            self.context.BeginDraw();
            self.context.Clear(None);
            self.brush.SetColor(&D2D1_COLOR_F {
                r: if phase % 2 == 1 { 1. } else { 0. },
                g: 0.,
                b: if phase % 2 == 1 { 0. } else { 1. },
                a: 1.,
            });
            self.context.FillRectangle(
                &D2D_RECT_F {
                    left: 8.,
                    top: 8.,
                    right: width as f32 / 2.,
                    bottom: height as f32 - 8.,
                },
                &self.brush,
            );
            self.brush.SetColor(&D2D1_COLOR_F {
                r: 0.,
                g: 1.,
                b: 0.,
                a: 0.5,
            });
            self.context.FillRectangle(
                &D2D_RECT_F {
                    left: width as f32 / 2.,
                    top: 8.,
                    right: width as f32 - 8.,
                    bottom: height as f32 - 8.,
                },
                &self.brush,
            );
            // The opaque marker never changes across revisions. Pixel checks
            // elsewhere still distinguish the red/blue revisions and alpha.
            self.brush.SetColor(&D2D1_COLOR_F {
                r: 0.,
                g: 1.,
                b: 0.,
                a: 1.,
            });
            self.context.FillRectangle(
                &D2D_RECT_F {
                    left: 8.,
                    top: 8.,
                    right: 14.,
                    bottom: 14.,
                },
                &self.brush,
            );
            self.context.EndDraw(None, None).unwrap();
            self.context.SetTarget(None::<&ID2D1Image>);
            self.surface.SetBuffer(&buffer.registered).unwrap();
            self.surface
                .SetSourceRect(&windows::Win32::Foundation::RECT {
                    left: 0,
                    top: 0,
                    right: width,
                    bottom: height,
                })
                .unwrap();
            assert_eq!(self.manager.GetNextPresentId(), u64::from(phase));
            self.manager.Present().unwrap();
        }
        index
    }
}

pub(super) fn child(root: &Path, handle: &OwnedHandle) {
    let _sta = crate::process::Sta::new().unwrap();
    let producer = match Producer::new(handle) {
        Ok(producer) => producer,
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
    for phase in 1..=FRAME_COUNT {
        read(root, &format!("draw-{phase}"));
        let index = producer.draw(phase);
        publish(root, &format!("ready-{phase}"), &format!("buffer {index}"));
    }
    println!("Composition Swapchain: {FRAME_COUNT} presentations using two GPU-only buffers");
    read(root, "stop");
}

#[test]
#[ignore = "interactive Windows 11 GPU; briefly displays a non-activating test window"]
fn composition_swapchain_cross_process_retirement_and_reuse() {
    assert!(cross_process_surface_actual_pixels_resize_and_restart(
        Some("composition")
    ));
}
