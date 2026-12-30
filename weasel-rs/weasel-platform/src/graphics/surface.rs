//! Swapchain, composition surface and drawing resource ownership.
use super::*;

pub(super) struct BackBuffer {
    pub(super) surface: IDXGISurface2,
    pub(super) bitmap: ID2D1Bitmap1,
}
impl BackBuffer {
    pub(super) fn attach(
        context: &ID2D1DeviceContext,
        swap_chain: &IDXGISwapChain1,
    ) -> Result<Self> {
        let properties = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
            },
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            ..Default::default()
        };
        // SAFETY: both interfaces live on the creating UI thread; the
        // returned surface and bitmap are independently reference counted.
        unsafe {
            let surface = swap_chain.GetBuffer::<IDXGISurface2>(0)?;
            let bitmap = context.CreateBitmapFromDxgiSurface(&surface, Some(&properties))?;
            context.SetTarget(&bitmap);
            Ok(Self { surface, bitmap })
        }
    }
}

pub(super) struct D2dDrawing {
    pub(super) imaging_factory: IWICImagingFactory,
    pub(super) icon_cache: Option<(isize, ID2D1Bitmap1)>,
    pub(super) d2d_factory: ID2D1Factory2,
    pub(super) context: ID2D1DeviceContext,
    pub(super) brush: ID2D1SolidColorBrush,
}

#[cfg(feature = "independent-presenter")]
pub(super) struct RemoteContent {
    pub(super) stream: weasel_ipc::render::wire::StreamId,
    _surface: windows::core::IUnknown,
    _handle: std::sync::Arc<std::os::windows::io::OwnedHandle>,
}
pub(super) struct WindowResources {
    pub(super) drawing: D2dDrawing,
    #[cfg(feature = "vello-base")]
    pub(super) drawing_device: Option<crate::render_diagnostics::DrawingDevice>,
    #[cfg(feature = "independent-presenter")]
    pub(super) dxgi_factory: IDXGIFactory2,
    #[cfg(feature = "independent-presenter")]
    pub(super) dxgi_device: IDXGIDevice,
    #[cfg(feature = "independent-presenter")]
    pub(super) staged: Cell<bool>,
    #[cfg(feature = "independent-presenter")]
    pub(super) remote_capacity: Option<(u32, u32)>,
    #[cfg(feature = "independent-presenter")]
    pub(super) remote_content: RefCell<Option<RemoteContent>>,
    pub(super) swap_chain: IDXGISwapChain1,
    pub(super) buffer: Option<BackBuffer>,
    pub(super) composition: IDCompositionDevice,
    pub(super) target: IDCompositionTarget,
    pub(super) visual: IDCompositionVisual,
    #[cfg(feature = "vello-base")]
    pub(super) vello_root: bool,
}
impl std::ops::Deref for WindowResources {
    type Target = D2dDrawing;
    fn deref(&self) -> &Self::Target {
        &self.drawing
    }
}
impl std::ops::DerefMut for WindowResources {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.drawing
    }
}
fn create_composition_swap_chain(
    factory: &IDXGIFactory2,
    device: &IDXGIDevice,
    width: u32,
    height: u32,
) -> Result<IDXGISwapChain1> {
    let description = DXGI_SWAP_CHAIN_DESC1 {
        Width: width,
        Height: height,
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
    // SAFETY: factory and device are live on the owning UI thread.
    unsafe { factory.CreateSwapChainForComposition(device, &description, None::<&IDXGIOutput>) }
}
/// Reserve the primary direction within the current work area, with a
/// bounded secondary growth bucket. The actual HWND and hit geometry never
/// include this transparent capacity. No oversized allocation on large panels.
#[cfg(feature = "independent-presenter")]
pub(super) fn independent_surface_capacity(
    width: u32,
    height: u32,
    work: (u32, u32),
) -> (u32, u32) {
    const MAX_DIM: u32 = 8192;
    const MAX_PIXELS: u64 = 16 * 1024 * 1024;
    let bucket = |n: u32| {
        n.checked_next_power_of_two()
            .unwrap_or(n)
            .min(MAX_DIM)
            .max(n)
    };
    let (w, h) = if width >= height {
        (bucket(width.max(work.0.min(MAX_DIM))), bucket(height))
    } else {
        (bucket(width), bucket(height.max(work.1.min(MAX_DIM))))
    };
    if u64::from(w) * u64::from(h) <= MAX_PIXELS {
        (w, h)
    } else {
        (width, height)
    }
}
#[cfg(all(test, feature = "independent-presenter"))]
mod capacity_tests {
    use super::independent_surface_capacity as capacity;
    #[test]
    fn retained_capacity_covers_normal_width_changes_without_large_allocations() {
        assert_eq!(capacity(696, 159, (2880, 1800)), (4096, 256));
        assert_eq!(capacity(159, 696, (2880, 1800)), (256, 2048));
        assert_eq!(capacity(4096, 4096, (8192, 8192)), (4096, 4096));
        assert_eq!(capacity(8192, 1024, (8192, 8192)), (8192, 1024));
    }
}
impl WindowResources {
    pub(super) fn create(
        shared: &SharedResources,
        hwnd: HWND,
        width: u32,
        height: u32,
        antialias: i32,
    ) -> Result<Self> {
        // SAFETY: the HWND was validated on this thread; shared resources
        // are borrowed from the same apartment. SDK operations own their COM output.
        unsafe {
            let base: &ID2D1Device = &shared.d2d_device;
            let context = base.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            context.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            context.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE(antialias));
            let swap_chain = create_composition_swap_chain(
                &shared.dxgi_factory,
                &shared.dxgi_device,
                width,
                height,
            )?;
            let buffer = BackBuffer::attach(&context, &swap_chain)?;
            let target = shared.composition.CreateTargetForHwnd(hwnd, true)?;
            let visual = shared.composition.CreateVisual()?;
            visual.SetContent(&swap_chain)?;
            target.SetRoot(&visual)?;
            shared.composition.Commit()?;
            let brush = context.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 1.0,
                },
                None,
            )?;
            Ok(Self {
                drawing: D2dDrawing {
                    imaging_factory: shared.imaging_factory.clone(),
                    icon_cache: None,
                    d2d_factory: shared.d2d_factory.clone(),
                    context,
                    brush,
                },
                #[cfg(feature = "vello-base")]
                drawing_device: shared.drawing_device,
                #[cfg(feature = "independent-presenter")]
                dxgi_factory: shared.dxgi_factory.clone(),
                #[cfg(feature = "independent-presenter")]
                dxgi_device: shared.dxgi_device.clone(),
                #[cfg(feature = "independent-presenter")]
                staged: Cell::new(false),
                #[cfg(feature = "independent-presenter")]
                remote_capacity: None,
                #[cfg(feature = "independent-presenter")]
                remote_content: RefCell::new(None),
                swap_chain,
                buffer: Some(buffer),
                composition: shared.composition.clone(),
                target,
                visual,
                #[cfg(feature = "vello-base")]
                vello_root: false,
            })
        }
    }

    pub(super) fn detach_buffer(&mut self) {
        // SAFETY: the context belongs to this owner, and no active draw
        // occurs during resize or destruction.
        unsafe {
            self.context.SetTarget(None::<&ID2D1Image>);
        }
        self.buffer = None;
    }

    #[cfg(feature = "independent-presenter")]
    pub(super) fn stage_resize(&mut self, width: u32, height: u32, work: (u32, u32)) -> Result<()> {
        // Resizing the candidate HWND need not replace the composition surface.
        // Clear and redraw the retained backing buffer; transparent unused
        // space stays transparent. Rebind the target released by C++ OnResize.
        #[cfg(test)]
        let exact = std::env::var_os("WEASEL_TEST_EXACT_CHAIN").is_some();
        #[cfg(not(test))]
        let exact = false;
        if !exact
            && let Some((w, h)) = self.remote_capacity
            && width <= w
            && height <= h
            && let Some(buffer) = &self.buffer
        {
            // SAFETY: the retained bitmap belongs to this device context and STA.
            unsafe {
                self.context.SetTarget(&buffer.bitmap);
            }
            return Ok(());
        }
        // Only growth beyond the retained capacity creates a staged chain.
        let (w, h) = if exact {
            (width, height)
        } else {
            independent_surface_capacity(width, height, work)
        };
        let chain = create_composition_swap_chain(&self.dxgi_factory, &self.dxgi_device, w, h)?;
        let buffer = BackBuffer::attach(&self.context, &chain)?;
        self.swap_chain = chain;
        self.buffer = Some(buffer);
        self.staged.set(true);
        self.remote_capacity = Some((w, h));
        Ok(())
    }
    #[cfg(feature = "independent-presenter")]
    pub(super) fn attach_remote_surface(
        &self,
        stream: weasel_ipc::render::wire::StreamId,
        handle: std::sync::Arc<std::os::windows::io::OwnedHandle>,
    ) -> Result<()> {
        use std::os::windows::io::AsRawHandle;
        if self
            .remote_content
            .borrow()
            .as_ref()
            .is_some_and(|content| content.stream == stream)
        {
            self.staged.set(false);
            return Ok(());
        }
        // SAFETY: authenticated read-only composition handle; graphics and HWND
        // are confined to the current owner thread. Keep the wrapper and handle
        // until a replacement visual has been successfully committed.
        unsafe {
            let surface =
                self.composition
                    .CreateSurfaceFromHandle(windows::Win32::Foundation::HANDLE(
                        handle.as_raw_handle(),
                    ))?;
            self.visual.SetContent(&surface)?;
            self.composition.Commit()?;
            self.remote_content.replace(Some(RemoteContent {
                stream,
                _surface: surface,
                _handle: handle,
            }));
            self.staged.set(false);
            Ok(())
        }
    }
    #[cfg(feature = "independent-presenter")]
    pub(super) fn present_composition(&self, interval: u32) -> Result<()> {
        // SAFETY: EndDraw completed; stage the new content only after a
        // successful submission. Existing visual owns the previous surface.
        unsafe {
            self.swap_chain.Present(interval, DXGI_PRESENT(0)).ok()?;
            if self.staged.get() || self.remote_content.borrow().is_some() {
                self.visual.SetContent(&self.swap_chain)?;
                self.composition.Commit()?;
                self.staged.set(false);
                self.remote_content.replace(None);
            }
        }
        Ok(())
    }
    pub(super) fn resize(&mut self, width: u32, height: u32) -> Result<()> {
        self.detach_buffer();
        // SAFETY: C++ has released its bitmap/surface projections before
        // this call; the swap chain and visual are live on this UI thread.
        unsafe {
            self.swap_chain.ResizeBuffers(
                2,
                width,
                height,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                DXGI_SWAP_CHAIN_FLAG(0),
            )?;
            self.buffer = Some(BackBuffer::attach(&self.context, &self.swap_chain)?);
            self.visual.SetContent(&self.swap_chain)?;
            #[cfg(feature = "independent-presenter")]
            {
                self.staged.set(false);
                self.remote_capacity = None;
                self.remote_content.replace(None);
            }
            #[cfg(feature = "vello-base")]
            if self.vello_root {
                return Ok(());
            }
            self.target.SetRoot(&self.visual)?;
            self.composition.Commit()
        }
    }

    pub(super) fn handles(&self) -> WindowHandles {
        WindowHandles {
            context: raw(&self.context),
            swap_chain: raw(&self.swap_chain),
            surface: self.buffer.as_ref().map_or(0, |b| raw(&b.surface)),
            bitmap: self.buffer.as_ref().map_or(0, |b| raw(&b.bitmap)),
            target: raw(&self.target),
            visual: raw(&self.visual),
            brush: raw(&self.brush),
        }
    }
}
impl Drop for WindowResources {
    fn drop(&mut self) {
        self.detach_buffer();
    }
}
