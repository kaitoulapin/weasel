//! Windows 11 Composition Swapchain producer. All native resources live on
//! the resident render STA; only the surface handle crosses the process boundary.
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows::{
    Win32::{
        Foundation::{E_POINTER, HANDLE, RECT},
        Graphics::{
            CompositionSwapchain::*,
            Direct2D::{Common::*, *},
            Direct3D11::*,
            Dxgi::{Common::*, *},
        },
    },
    core::{Error, GUID, HRESULT, Interface},
};
use windows_sys::Win32::{
    Foundation::WAIT_OBJECT_0,
    System::{
        LibraryLoader::{GetModuleHandleW, GetProcAddress},
        Threading::WaitForMultipleObjects,
    },
};

fn factory(device: &ID3D11Device) -> Result<IPresentationFactory, String> {
    // dcomp is already loaded by this graphics module. Resolve the Windows 11
    // export dynamically so old Windows can load the renderer and use BGRA.
    let dll = "dcomp.dll\0".encode_utf16().collect::<Vec<_>>();
    // SAFETY: terminated module and symbol names; the module is statically used elsewhere.
    let symbol = unsafe {
        let module = GetModuleHandleW(dll.as_ptr());
        if module.is_null() {
            return Err("DirectComposition unavailable".into());
        }
        GetProcAddress(module, c"CreatePresentationFactory".as_ptr().cast())
    }
    .ok_or("Windows Composition Swapchain not available")?;
    type Create = unsafe extern "system" fn(
        *mut std::ffi::c_void,
        *const GUID,
        *mut *mut std::ffi::c_void,
    ) -> HRESULT;
    // SAFETY: export signature is defined by presentation.h; live device, IID, out pointer.
    let create: Create = unsafe { std::mem::transmute(symbol) };
    let mut result = std::ptr::null_mut();
    // SAFETY: verified export signature and live COM device, IID and writable out-pointer.
    unsafe { create(device.as_raw(), &IPresentationFactory::IID, &mut result) }
        .ok()
        .map_err(|e| e.to_string())?;
    if result.is_null() {
        return Err("null presentation factory".into());
    }
    // SAFETY: successful COM creation transferred one owned interface reference.
    Ok(unsafe { IPresentationFactory::from_raw(result) })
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
        capacity: (u32, u32),
    ) -> windows::core::Result<Self> {
        // SAFETY: native GPU-only resource and context belong to the same STA.
        unsafe {
            let mut texture = None;
            device.CreateTexture2D(
                &D3D11_TEXTURE2D_DESC {
                    Width: capacity.0,
                    Height: capacity.1,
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
            let available = OwnedHandle::from_raw_handle(registered.GetAvailableEvent()?.0);
            Ok(Self {
                bitmap,
                registered,
                available,
            })
        }
    }
}
pub(super) struct FlexibleSurface {
    buffers: [Buffer; 2],
    surface: IPresentationSurface,
    manager: IPresentationManager,
    lost: OwnedHandle,
    next: usize,
    capacity: (u32, u32),
}
impl FlexibleSurface {
    pub(super) fn new(
        device: &ID3D11Device,
        context: &ID2D1DeviceContext,
        handle: &OwnedHandle,
        capacity: (u32, u32),
    ) -> Result<Self, String> {
        // SAFETY: inspect the actual live adapter before claiming GPU composition;
        // a WARP fallback must remain on the compatibility path.
        let desc = unsafe {
            device
                .cast::<windows::Win32::Graphics::Dxgi::IDXGIDevice>()
                .and_then(|dxgi| dxgi.GetAdapter())
                .and_then(|adapter| adapter.cast::<windows::Win32::Graphics::Dxgi::IDXGIAdapter1>())
                .and_then(|adapter| adapter.GetDesc1())
        }
        .map_err(|e| e.to_string())?;
        if desc.Flags & windows::Win32::Graphics::Dxgi::DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
            return Err("software adapter does not qualify for GPU surface".into());
        }
        let factory = factory(device)?;
        // SAFETY: live GPU device, validated handle from renderer bootstrap, native surface lifetime
        // is bound to the persistent target which owns the handle.
        let result = unsafe {
            if factory.IsPresentationSupported() == 0 {
                return Err("Composition Swapchain unsupported by adapter".into());
            }
            (|| -> windows::core::Result<Self> {
                let manager = factory.CreatePresentationManager()?;
                let surface = manager.CreatePresentationSurface(HANDLE(handle.as_raw_handle()))?;
                surface.SetAlphaMode(DXGI_ALPHA_MODE_PREMULTIPLIED)?;
                surface.SetColorSpace(DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709)?;
                let lost = OwnedHandle::from_raw_handle(manager.GetLostEvent()?.0);
                let buffers = [
                    Buffer::new(device, context, &manager, capacity)?,
                    Buffer::new(device, context, &manager, capacity)?,
                ];
                Ok(Self {
                    buffers,
                    surface,
                    manager,
                    lost,
                    next: 0,
                    capacity,
                })
            })()
        };
        result.map_err(|e| e.to_string())
    }
    pub(super) fn begin(&mut self) -> Result<&ID2D1Bitmap1, String> {
        let events = [
            self.lost.as_raw_handle(),
            self.buffers[self.next].available.as_raw_handle(),
        ];
        // SAFETY: both owned events live through bounded worker-thread wait; loss takes precedence.
        let result =
            unsafe { WaitForMultipleObjects(events.len() as u32, events.as_ptr(), 0, 3000) };
        if result != WAIT_OBJECT_0 + 1 {
            return Err(format!("composition buffer unavailable: {result}"));
        }
        let buffer = &self.buffers[self.next];
        // SAFETY: registered buffer belongs to this producer; OS owns retirement.
        if unsafe { buffer.registered.IsAvailable() }.map_err(|e| e.to_string())? == 0 {
            return Err("composition buffer in use".into());
        }
        Ok(&buffer.bitmap)
    }
    pub(super) fn present(&mut self, width: u32, height: u32) -> Result<(), String> {
        if width > self.capacity.0 || height > self.capacity.1 {
            return Err("composition capacity exceeded".into());
        }
        // SAFETY: begin obtained available buffer, D2D draw completed and detached.
        unsafe {
            self.surface
                .SetBuffer(&self.buffers[self.next].registered)
                .and_then(|_| {
                    self.surface.SetSourceRect(&RECT {
                        left: 0,
                        top: 0,
                        right: width as i32,
                        bottom: height as i32,
                    })
                })
                .and_then(|_| self.manager.Present())
        }
        .map_err(|e| e.to_string())?;
        self.next = (self.next + 1) % self.buffers.len();
        Ok(())
    }
}
