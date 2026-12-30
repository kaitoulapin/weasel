//! Shared DirectX devices, factories and COM ownership.
use super::*;

// Match upstream: the diagnostic layer is opt-in via debug builds, never in Release.
pub(super) const D2D_FACTORY_OPTIONS: D2D1_FACTORY_OPTIONS = D2D1_FACTORY_OPTIONS {
    debugLevel: if cfg!(debug_assertions) {
        D2D1_DEBUG_LEVEL_INFORMATION
    } else {
        D2D1_DEBUG_LEVEL_NONE
    },
};

pub(super) struct SharedResources {
    pub(super) direct3d: ID3D11Device,
    #[cfg(feature = "vello-base")]
    pub(super) drawing_device: Option<crate::render_diagnostics::DrawingDevice>,
    pub(super) dxgi_device: IDXGIDevice,
    pub(super) dxgi_factory: IDXGIFactory2,
    pub(super) d2d_factory: ID2D1Factory2,
    pub(super) d2d_device: ID2D1Device1,
    pub(super) composition: IDCompositionDevice,
    pub(super) write_factory: IDWriteFactory2,
    pub(super) imaging_factory: IWICImagingFactory,
}

pub(super) fn create_direct3d_device_for(kind: D3D_DRIVER_TYPE) -> Result<ID3D11Device> {
    create_direct3d_device_flags(kind, D3D11_CREATE_DEVICE_BGRA_SUPPORT)
}
fn create_direct3d_device_flags(
    kind: D3D_DRIVER_TYPE,
    flags: D3D11_CREATE_DEVICE_FLAG,
) -> Result<ID3D11Device> {
    const LEVELS: [D3D_FEATURE_LEVEL; 7] = [
        D3D_FEATURE_LEVEL_11_1,
        D3D_FEATURE_LEVEL_11_0,
        D3D_FEATURE_LEVEL_10_1,
        D3D_FEATURE_LEVEL_10_0,
        D3D_FEATURE_LEVEL_9_3,
        D3D_FEATURE_LEVEL_9_2,
        D3D_FEATURE_LEVEL_9_1,
    ];
    let mut device = None;
    // SAFETY: SDK calls a live out-pointer; the COM interface owns its returned reference.
    unsafe {
        D3D11CreateDevice(
            None::<&IDXGIAdapter>,
            kind,
            HMODULE::default(),
            flags,
            Some(&LEVELS),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )?;
    }
    device.ok_or_else(|| Error::from_hresult(E_POINTER))
}

#[cfg(feature = "vello-base")]
pub(super) fn actual_d2d_device(
    device: &ID3D11Device,
) -> Option<crate::render_diagnostics::DrawingDevice> {
    use crate::render_diagnostics::DrawingDevice;
    let dxgi = device.cast::<IDXGIDevice>().ok()?;
    // SAFETY: the live device returns an owned adapter reference.
    let adapter = unsafe { dxgi.GetAdapter().ok()? }
        .cast::<IDXGIAdapter1>()
        .ok()?;
    // SAFETY: the adapter belongs to the live device; the description is a value.
    let desc = unsafe { adapter.GetDesc1().ok()? };
    Some(if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
        // The D3D11 factory above only creates hardware or WARP devices.
        DrawingDevice::Warp
    } else {
        DrawingDevice::Hardware
    })
}

// Preserve WARP preference in legacy/in-process rendering.
fn create_direct3d_device() -> Result<ID3D11Device> {
    create_direct3d_device_for(D3D_DRIVER_TYPE_WARP)
        .or_else(|_| create_direct3d_device_for(D3D_DRIVER_TYPE_HARDWARE))
}

#[cfg(feature = "independent-renderer")]
pub(super) fn create_independent_direct3d_device(
    preference: weasel_core::render_backend::D2dDevicePreference,
) -> Result<ID3D11Device> {
    if preference == weasel_core::render_backend::D2dDevicePreference::CpuFirst {
        return create_direct3d_device();
    }
    // The standalone worker does not load vendor drivers in the TSF host.
    create_direct3d_device_flags(
        D3D_DRIVER_TYPE_HARDWARE,
        D3D11_CREATE_DEVICE_BGRA_SUPPORT
            | D3D11_CREATE_DEVICE_SINGLETHREADED
            | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS,
    )
    .or_else(|_| create_direct3d_device_for(D3D_DRIVER_TYPE_HARDWARE))
    .or_else(|_| create_direct3d_device_for(D3D_DRIVER_TYPE_WARP))
}
impl SharedResources {
    fn create() -> Result<Self> {
        Self::with_device(create_direct3d_device()?)
    }
    fn with_device(direct3d: ID3D11Device) -> Result<Self> {
        let dxgi_device = direct3d.cast::<IDXGIDevice>()?;
        // SAFETY: factory creation needs no borrowed resources; the current
        // UI thread owns this factory and has initialized COM.
        let (dxgi_factory, d2d_factory, d2d_device, composition, write_factory, imaging_factory) = unsafe {
            let dxgi_factory = CreateDXGIFactory2::<IDXGIFactory2>(DXGI_CREATE_FACTORY_FLAGS(0))?;
            let d2d_factory = D2D1CreateFactory::<ID2D1Factory2>(
                D2D1_FACTORY_TYPE_SINGLE_THREADED,
                Some(&D2D_FACTORY_OPTIONS),
            )?;
            let d2d_device = d2d_factory.CreateDevice(&dxgi_device)?;
            let composition = DCompositionCreateDevice::<_, IDCompositionDevice>(&dxgi_device)?;
            let write_factory = DWriteCreateFactory::<IDWriteFactory2>(DWRITE_FACTORY_TYPE_SHARED)?;
            let imaging_factory = CoCreateInstance::<_, IWICImagingFactory>(
                &CLSID_WICImagingFactory,
                None,
                CLSCTX_INPROC_SERVER,
            )?;
            (
                dxgi_factory,
                d2d_factory,
                d2d_device,
                composition,
                write_factory,
                imaging_factory,
            )
        };
        Ok(Self {
            #[cfg(feature = "vello-base")]
            drawing_device: actual_d2d_device(&direct3d),
            direct3d,
            dxgi_device,
            dxgi_factory,
            d2d_factory,
            d2d_device,
            composition,
            write_factory,
            imaging_factory,
        })
    }
    fn handles(&self) -> SharedHandles {
        SharedHandles {
            direct3d: raw(&self.direct3d),
            dxgi_device: raw(&self.dxgi_device),
            dxgi_factory: raw(&self.dxgi_factory),
            d2d_factory: raw(&self.d2d_factory),
            d2d_device: raw(&self.d2d_device),
            composition: raw(&self.composition),
            write_factory: raw(&self.write_factory),
            imaging_factory: raw(&self.imaging_factory),
        }
    }
}

pub struct SharedGraphics {
    pub(super) resources: Option<SharedResources>,
    pub(super) _thread: PhantomData<Rc<()>>,
}

pub fn new_shared_graphics() -> Box<SharedGraphics> {
    Box::new(SharedGraphics {
        resources: None,
        _thread: PhantomData,
    })
}

impl SharedGraphics {
    #[cfg(feature = "independent-renderer")]
    pub(super) fn ensure_standalone(
        &mut self,
        preference: weasel_core::render_backend::D2dDevicePreference,
    ) -> Result<()> {
        if self.resources.is_none() {
            self.resources = Some(SharedResources::with_device(
                create_independent_direct3d_device(preference)?,
            )?);
        }
        Ok(())
    }
    pub fn ensure(&mut self) -> i32 {
        code((|| {
            if self.resources.is_none() {
                self.resources = Some(SharedResources::create()?);
            }
            Ok(())
        })())
    }
    pub fn reset(&mut self) {
        self.resources = None;
    }
    pub fn handles(&self) -> SharedHandles {
        self.resources
            .as_ref()
            .map_or_else(SharedHandles::default, SharedResources::handles)
    }
}
