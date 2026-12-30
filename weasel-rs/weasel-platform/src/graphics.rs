//! Owns the Direct3D/Direct2D/DirectWrite/DirectComposition resources on
//! the creating UI thread. Native callers must drain these owners outside
//! the loader lock. CXX exposes temporary borrowed interface addresses for
//! the remaining C++ draw adapter; it never transfers raw ownership.
#[cfg(feature = "independent-presenter")]
use std::cell::{Cell, RefCell};
use std::{marker::PhantomData, rc::Rc};
// The native static archive includes the shared rendering/model exports.
pub use weasel_core as render_core;
use windows::{
    Win32::{
        Foundation::{E_INVALIDARG, E_POINTER, HMODULE, HWND},
        Graphics::{
            Direct2D::{Common::*, *},
            Direct3D::*,
            Direct3D11::*,
            DirectComposition::*,
            DirectWrite::*,
            Dxgi::{Common::*, *},
            Imaging::{CLSID_WICImagingFactory, IWICImagingFactory},
        },
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
    },
    core::{Error, Interface, Result},
};

#[cxx::bridge(namespace = "weasel::graphics")]
pub mod bridge {
    #[derive(Default)]
    pub struct SharedHandles {
        pub direct3d: usize,
        pub dxgi_device: usize,
        pub dxgi_factory: usize,
        pub d2d_factory: usize,
        pub d2d_device: usize,
        pub composition: usize,
        pub write_factory: usize,
        pub imaging_factory: usize,
    }

    #[derive(Default)]
    pub struct WindowHandles {
        pub context: usize,
        pub swap_chain: usize,
        pub surface: usize,
        pub bitmap: usize,
        pub target: usize,
        pub visual: usize,
        pub brush: usize,
    }

    #[derive(Default)]
    pub struct LayoutSettings {
        pub work_area: Rect,
        pub factory: usize,
        pub dpi_font: f32,
        pub dpi_layout: f32,
        pub icon_size: i32,
    }
    #[derive(Default)]
    pub struct ActiveFontHandles {
        pub preedit: usize,
        pub candidate: usize,
        pub label: usize,
        pub comment: usize,
    }
    pub struct RenderInputs {
        pub preedit: usize,
        pub candidate: usize,
        pub label: usize,
        pub comment: usize,
        pub shadow_x: i32,
        pub shadow_y: i32,
        pub blur_radius: f32,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum RenderStage {
        Begin,
        End,
        Present,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum RecoveryStage {
        Refresh,
        BeforeDraw,
        Resize,
        DrawBegin,
        DrawEnd,
        Present,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum RecoveryPlan {
        None,
        Rebuild,
        ResetShared,
        ResetAndRebuild,
    }
    pub struct RenderOutcome {
        pub hr: i32,
        pub stage: RenderStage,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum RemoteFrameState {
        Inactive,
        Pending,
        Ready,
        Failed,
    }

    #[derive(Clone, Copy)]
    pub struct RemoteDrawRequest {
        pub hwnd: isize,
        pub anchor: Rect,
        pub work: Rect,
        pub dpi: u32,
        pub mode: u8,
        pub reversed: bool,
        pub hover: i32,
        pub bar_scale: f32,
        pub highlighted_override: i32,
    }
    pub struct ExternalDrawRequest {
        pub hwnd: isize,
        pub anchor: Rect,
        pub work: Rect,
        pub dpi: u32,
        pub mode: u8,
    }
    pub struct ExternalAction {
        pub action: CandidateAction,
        pub index: usize,
    }
    pub struct FillSettings {
        pub radius: f32,
        pub shadow: bool,
        pub shadow_x: i32,
        pub shadow_y: i32,
        pub blur_radius: f32,
    }
    pub struct FontMapping {
        pub family: Vec<u16>,
        pub first: u32,
        pub last: u32,
    }
    pub struct FontDefinition {
        pub weight: i32,
        pub style: i32,
        pub stretch: i32,
        pub mappings: Vec<FontMapping>,
    }
    pub struct FontSettings {
        pub dpi_scale: f32,
        pub linespacing: i32,
        pub baseline: i32,
        pub vertical: bool,
        pub left_to_right: bool,
        pub automatic: bool,
    }
    pub struct TextMeasureSettings {
        pub max_width: i32,
        pub max_height: i32,
        pub horizontal: bool,
        pub vertical: bool,
        pub left_to_right: bool,
        pub automatic: bool,
    }
    #[derive(Default)]
    pub struct TextMeasure {
        pub width: i32,
        pub height: i32,
        pub hr: i32,
    }
    pub struct LayoutHandle {
        pub address: usize,
        pub hr: i32,
    }
    pub struct LineMetrics {
        pub height: i32,
        pub baseline: i32,
    }

    unsafe extern "C++" {
        include!("weasel_layout_bridge.h");
        #[namespace = "weasel::layout_data"]
        type Rect = weasel_core::candidate::layout::Rect;
        #[namespace = "weasel::layout_data"]
        type Corners = weasel_core::candidate::path::Corners;
        #[namespace = "weasel::layout_data"]
        type TextDirection = weasel_core::candidate::scene::TextDirection;
        #[namespace = "weasel::layout_data"]
        type RenderScene = weasel_core::candidate::scene::RenderScene;
        #[namespace = "weasel::style_data"]
        type Style = weasel_core::Style;
        #[namespace = "weasel::layout_data"]
        type FrameContent = weasel_core::candidate::frame::FrameContent;
        #[namespace = "weasel::layout_data"]
        type CandidateAction = weasel_core::candidate::frame::CandidateAction;
        #[namespace = "weasel::layout_data"]
        type CandidateFrame = weasel_core::candidate::frame::CandidateFrame;
        #[namespace = "weasel::layout_data"]
        type FrameStatus = weasel_core::candidate::frame::FrameStatus;
        #[namespace = "weasel::layout_data"]
        type FrameLayout = weasel_core::candidate::frame::FrameLayout;
        #[namespace = "weasel::layout_data"]
        type FontSizes = weasel_core::candidate::chrome::FontSizes;
    }

    extern "Rust" {
        fn set_vello_requested(enabled: bool, gpu_backend: &str);
        fn recovery_plan(stage: RecoveryStage, hr: i32, attached: bool) -> RecoveryPlan;
        unsafe fn removed_reason(address: usize) -> i32;
        unsafe fn highlight_overflow(
            address: usize,
            background: Rect,
            highlight: Rect,
            background_radius: i32,
            highlight_radius: i32,
        ) -> bool;
        unsafe fn create_path(
            address: usize,
            rect: Rect,
            radius: f32,
            corners: Corners,
        ) -> LayoutHandle;
        fn begin_draw(self: &WindowGraphics) -> bool;
        fn end_draw(self: &WindowGraphics) -> i32;
        fn present(self: &WindowGraphics) -> i32;
        unsafe fn draw_scene(
            self: &mut WindowGraphics,
            text: &TextGraphics,
            scene: &RenderScene,
            style: &Style,
            inputs: &RenderInputs,
        ) -> RenderOutcome;
        fn draw_icon(self: &mut WindowGraphics, icon: isize, rect: Rect) -> i32;
        type TextGraphics;
        fn new_text_graphics() -> Box<TextGraphics>;
        fn set_factory(self: &mut TextGraphics, shared: &SharedGraphics);
        fn clear_cache(self: &mut TextGraphics);
        fn configure_fonts(
            self: &mut TextGraphics,
            font_style: &Style,
            device_style: &Style,
            points: FontSizes,
            dpi_font: f32,
        );
        fn active_handles(self: &TextGraphics) -> ActiveFontHandles;
        unsafe fn column_floor(
            self: &mut TextGraphics,
            address: usize,
            comment: bool,
            settings: &TextMeasureSettings,
        ) -> i32;
        unsafe fn build_layout(
            self: &mut TextGraphics,
            content: &FrameContent,
            status: &FrameStatus,
            style: &Style,
            device_style: &Style,
            settings: &LayoutSettings,
        ) -> FrameLayout;
        unsafe fn layout(
            self: &TextGraphics,
            address: usize,
            text: &[u16],
            width: f32,
            height: f32,
        ) -> LayoutHandle;
        unsafe fn measure(
            self: &TextGraphics,
            address: usize,
            text: &[u16],
            settings: &TextMeasureSettings,
        ) -> TextMeasure;
        fn line_metrics(font_size: f32, linespacing: i32, baseline: i32) -> LineMetrics;

        fn prepare_remote_frame(
            self: &mut WindowGraphics,
            frame: &CandidateFrame,
            request: RemoteDrawRequest,
        ) -> RemoteFrameState;
        fn remote_frame(
            self: &mut WindowGraphics,
            frame: &CandidateFrame,
            request: RemoteDrawRequest,
        ) -> bool;
        fn remote_hide(self: &mut WindowGraphics);
        fn remote_retains_frame(self: &WindowGraphics, mode: u8) -> bool;
        fn strict_remote_mode(mode: u8) -> bool;
        fn independent_remote_mode(mode: u8) -> bool;
        fn remote_clear(self: &mut WindowGraphics);
        type ExternalPresenter;
        fn new_external_presenter() -> Box<ExternalPresenter>;
        fn renderer_owned_mode(mode: u8) -> bool;
        fn submit(
            self: &mut ExternalPresenter,
            content: &FrameContent,
            status: &FrameStatus,
            style: &Style,
            request: ExternalDrawRequest,
        ) -> bool;
        fn hide(self: &mut ExternalPresenter);
        fn shown(self: &ExternalPresenter) -> bool;
        fn reversed(self: &ExternalPresenter) -> bool;
        fn take_action(self: &mut ExternalPresenter) -> ExternalAction;
        type SharedGraphics;
        type WindowGraphics;
        fn new_shared_graphics() -> Box<SharedGraphics>;
        fn ensure(self: &mut SharedGraphics) -> i32;
        fn reset(self: &mut SharedGraphics);
        fn handles(self: &SharedGraphics) -> SharedHandles;
        fn new_window_graphics() -> Box<WindowGraphics>;
        fn rebuild(
            self: &mut WindowGraphics,
            shared: &SharedGraphics,
            hwnd: isize,
            width: u32,
            height: u32,
            antialias: i32,
        ) -> i32;
        fn resize(self: &mut WindowGraphics, width: u32, height: u32) -> i32;
        fn clear(self: &mut WindowGraphics);
        fn handles(self: &WindowGraphics) -> WindowHandles;
    }
}

use bridge::{SharedHandles, WindowHandles};
mod draw;
mod external;
use external::{ExternalPresenter, new_external_presenter, renderer_owned_mode};
mod icon;
mod recovery;
#[cfg(any(feature = "remote-transport", all(test, feature = "vello-base")))]
mod remote;
mod text;
#[cfg(feature = "vello-base")]
mod vello_draw;
use draw::create_path;
use recovery::{recovery_plan, removed_reason};
use text::highlight_overflow;
use text::{TextGraphics, line_metrics, new_text_graphics};
#[cfg(feature = "independent-renderer")]
pub use vello_draw::independent;

fn code(result: Result<()>) -> i32 {
    result.map_or_else(|e| e.code().0, |_| 0)
}
fn raw<T: Interface>(value: &T) -> usize {
    value.as_raw() as usize
}

// Match upstream: the diagnostic layer is opt-in via debug builds, never in Release.
const D2D_FACTORY_OPTIONS: D2D1_FACTORY_OPTIONS = D2D1_FACTORY_OPTIONS {
    debugLevel: if cfg!(debug_assertions) {
        D2D1_DEBUG_LEVEL_INFORMATION
    } else {
        D2D1_DEBUG_LEVEL_NONE
    },
};

struct SharedResources {
    direct3d: ID3D11Device,
    #[cfg(feature = "vello-base")]
    drawing_device: Option<crate::render_diagnostics::DrawingDevice>,
    dxgi_device: IDXGIDevice,
    dxgi_factory: IDXGIFactory2,
    d2d_factory: ID2D1Factory2,
    d2d_device: ID2D1Device1,
    composition: IDCompositionDevice,
    write_factory: IDWriteFactory2,
    imaging_factory: IWICImagingFactory,
}

fn create_direct3d_device_for(kind: D3D_DRIVER_TYPE) -> Result<ID3D11Device> {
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
fn actual_d2d_device(device: &ID3D11Device) -> Option<crate::render_diagnostics::DrawingDevice> {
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
fn create_independent_direct3d_device(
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
    resources: Option<SharedResources>,
    _thread: PhantomData<Rc<()>>,
}

pub fn new_shared_graphics() -> Box<SharedGraphics> {
    Box::new(SharedGraphics {
        resources: None,
        _thread: PhantomData,
    })
}

impl SharedGraphics {
    #[cfg(feature = "independent-renderer")]
    fn ensure_standalone(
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

struct BackBuffer {
    surface: IDXGISurface2,
    bitmap: ID2D1Bitmap1,
}
impl BackBuffer {
    fn attach(context: &ID2D1DeviceContext, swap_chain: &IDXGISwapChain1) -> Result<Self> {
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

struct D2dDrawing {
    imaging_factory: IWICImagingFactory,
    icon_cache: Option<(isize, ID2D1Bitmap1)>,
    d2d_factory: ID2D1Factory2,
    context: ID2D1DeviceContext,
    brush: ID2D1SolidColorBrush,
}

#[cfg(feature = "independent-presenter")]
struct RemoteContent {
    stream: weasel_ipc::render::wire::StreamId,
    _surface: windows::core::IUnknown,
    _handle: std::sync::Arc<std::os::windows::io::OwnedHandle>,
}
struct WindowResources {
    drawing: D2dDrawing,
    #[cfg(feature = "vello-base")]
    drawing_device: Option<crate::render_diagnostics::DrawingDevice>,
    #[cfg(feature = "independent-presenter")]
    dxgi_factory: IDXGIFactory2,
    #[cfg(feature = "independent-presenter")]
    dxgi_device: IDXGIDevice,
    #[cfg(feature = "independent-presenter")]
    staged: Cell<bool>,
    #[cfg(feature = "independent-presenter")]
    remote_capacity: Option<(u32, u32)>,
    #[cfg(feature = "independent-presenter")]
    remote_content: RefCell<Option<RemoteContent>>,
    swap_chain: IDXGISwapChain1,
    buffer: Option<BackBuffer>,
    composition: IDCompositionDevice,
    target: IDCompositionTarget,
    visual: IDCompositionVisual,
    #[cfg(feature = "vello-base")]
    vello_root: bool,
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
fn independent_surface_capacity(width: u32, height: u32, work: (u32, u32)) -> (u32, u32) {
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
    fn create(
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

    fn detach_buffer(&mut self) {
        // SAFETY: the context belongs to this owner, and no active draw
        // occurs during resize or destruction.
        unsafe {
            self.context.SetTarget(None::<&ID2D1Image>);
        }
        self.buffer = None;
    }

    #[cfg(feature = "independent-presenter")]
    fn stage_resize(&mut self, width: u32, height: u32, work: (u32, u32)) -> Result<()> {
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
    fn attach_remote_surface(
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
    fn present_composition(&self, interval: u32) -> Result<()> {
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
    fn resize(&mut self, width: u32, height: u32) -> Result<()> {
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

    fn handles(&self) -> WindowHandles {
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

pub struct WindowGraphics {
    resources: Option<WindowResources>,
    icons: icon::StatusIcons,
    #[cfg(feature = "independent-presenter")]
    remote: remote::client::RemotePresenter,
    #[cfg(feature = "independent-presenter")]
    remote_trace: Option<(u8, u64, isize)>,
    #[cfg(feature = "independent-presenter")]
    remote_work: (u32, u32),
    #[cfg(feature = "vello-base")]
    vello: Option<vello_draw::VelloState>,
    _thread: PhantomData<Rc<()>>,
}
pub fn new_window_graphics() -> Box<WindowGraphics> {
    Box::new(WindowGraphics {
        resources: None,
        icons: icon::StatusIcons::default(),
        #[cfg(feature = "independent-presenter")]
        remote: Default::default(),
        #[cfg(feature = "independent-presenter")]
        remote_trace: None,
        #[cfg(feature = "independent-presenter")]
        remote_work: (0, 0),
        #[cfg(feature = "vello-base")]
        vello: None,
        _thread: PhantomData,
    })
}
pub fn independent_remote_mode(mode: u8) -> bool {
    cfg!(feature = "independent-presenter")
        && !weasel_core::render_backend::renderer_owned_mode(mode)
        && weasel_core::render_backend::decode_independent_mode(mode).is_some()
}
pub fn strict_remote_mode(mode: u8) -> bool {
    independent_remote_mode(mode)
        && weasel_core::render_backend::decode_independent_mode(mode)
            .is_some_and(|(_, strict)| strict)
}
impl WindowGraphics {
    #[cfg(feature = "independent-presenter")]
    fn trace_remote(&self, event: impl std::fmt::Display) {
        Self::trace_remote_context(self.remote_trace, event);
    }
    #[cfg(feature = "independent-presenter")]
    fn trace_remote_context(context: Option<(u8, u64, isize)>, event: impl std::fmt::Display) {
        if cfg!(feature = "tsf-diagnostics")
            && let Some((mode, revision, hwnd)) = context
        {
            remote::client::client_trace(
                mode,
                &format!("trace hwnd={hwnd:x} revision={revision} {event}"),
            );
        }
    }
    pub fn prepare_remote_frame(
        &mut self,
        frame: &weasel_core::candidate::frame::CandidateFrame,
        request: bridge::RemoteDrawRequest,
    ) -> bridge::RemoteFrameState {
        #[cfg(feature = "independent-presenter")]
        {
            let strict = strict_remote_mode(request.mode);
            self.remote_trace = strict.then_some((request.mode, frame.revision(), request.hwnd));
            self.remote_work = (
                request.work.right.saturating_sub(request.work.left).max(0) as u32,
                request.work.bottom.saturating_sub(request.work.top).max(0) as u32,
            );
            #[cfg(test)]
            if self.remote.endpoint.is_some() {
                self.remote_trace = None;
            }
            let was_shown = self.remote.shown();
            let hwnd = request.hwnd;
            let state = self.remote.prepare(frame, request);
            if was_shown && state == bridge::RemoteFrameState::Inactive {
                self.trace_remote(format_args!(
                    "inactive hidden={} composing={} candidates={}",
                    frame.hidden(),
                    frame.status().composing,
                    frame.content().candidates.len()
                ));
            }
            // A composing TSF candidate window is still hidden until its
            // first valid frame is placed and presented. Do not spend a WARP
            // draw/present on transparent pixels that cannot be seen. Visible
            // windows and explicit failures keep the existing blank policy.
            let hidden_first = state == bridge::RemoteFrameState::Pending
                && !self.remote.shown()
                && frame.status().composing
                // SAFETY: the request HWND is owned by the calling UI thread.
                && unsafe { windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible(hwnd as _) == 0 };
            if strict
                && (state == bridge::RemoteFrameState::Failed
                    || (state == bridge::RemoteFrameState::Pending
                        && !self.remote.shown()
                        && !hidden_first))
            {
                if self.remote.needs_blank() {
                    if state == bridge::RemoteFrameState::Failed {
                        remote::client::client_trace(request.mode, "request failed; clearing");
                    } else {
                        self.trace_remote("first frame pending; clearing");
                    }
                }
                self.remote_clear();
            }
            state
        }
        #[cfg(not(feature = "independent-presenter"))]
        {
            let _ = (frame, request);
            bridge::RemoteFrameState::Inactive
        }
    }
    pub fn remote_frame(
        &mut self,
        frame: &weasel_core::candidate::frame::CandidateFrame,
        request: bridge::RemoteDrawRequest,
    ) -> bool {
        #[cfg(feature = "independent-presenter")]
        {
            let strict = strict_remote_mode(request.mode);
            if self.prepare_remote_frame(frame, request) != bridge::RemoteFrameState::Ready {
                return false;
            }
            let was_shown = self.remote.shown();
            let staged = self.resources.as_ref().is_some_and(|w| w.staged.get());
            let before_surface = self
                .resources
                .as_ref()
                .and_then(|w| w.remote_content.borrow().as_ref().map(|c| c.stream));
            if let Some(window) = &mut self.resources
                && self.remote.present(window)
            {
                let after_surface = window.remote_content.borrow().as_ref().map(|c| c.stream);
                let direct = after_surface.is_some();
                let staged = if direct {
                    before_surface != after_surface
                } else {
                    staged || before_surface.is_some()
                };
                if staged || !was_shown {
                    #[cfg(feature = "tsf-diagnostics")]
                    {
                        let mut bounds = windows::Win32::Foundation::RECT::default();
                        // SAFETY: GetWindowRect validates the borrowed HWND and writes only bounds.
                        let valid = unsafe {
                            windows::Win32::UI::WindowsAndMessaging::GetWindowRect(
                                HWND(request.hwnd as *mut std::ffi::c_void),
                                &mut bounds,
                            )
                        }
                        .is_ok();
                        self.trace_remote(format_args!(
                        "presented direct={direct} staged={staged} previous_visible={was_shown} bounds_valid={valid} bounds={},{},{},{}",
                        bounds.left, bounds.top, bounds.right, bounds.bottom,
                    ));
                    }
                    #[cfg(not(feature = "tsf-diagnostics"))]
                    self.trace_remote(format_args!(
                        "presented direct={direct} staged={staged} previous_visible={was_shown}"
                    ));
                }
                return true;
            }
            if strict {
                remote::client::client_trace(request.mode, "presentation failed; clearing");
                self.remote_clear();
            }
        }
        #[cfg(not(feature = "independent-presenter"))]
        let _ = (frame, request);
        false
    }
    /// True only while a successfully presented candidate image is retained.
    pub fn remote_retains_frame(&self, mode: u8) -> bool {
        #[cfg(feature = "independent-presenter")]
        {
            independent_remote_mode(mode)
                && self.resources.is_some()
                && self.remote.retains_content(strict_remote_mode(mode))
        }
        #[cfg(not(feature = "independent-presenter"))]
        {
            let _ = mode;
            false
        }
    }
    pub fn remote_clear(&mut self) {
        #[cfg(feature = "independent-presenter")]
        if self.remote.needs_blank()
            && let Some(window) = &mut self.resources
        {
            Self::trace_remote_context(self.remote_trace, "explicit transparent clear");
            // SAFETY: owner thread, no active native draw. Blank only on
            // first/policy transition, explicit failure or hide, not each
            // pending candidate revision.
            unsafe {
                window.context.BeginDraw();
                window.context.Clear(None);
                if window.context.EndDraw(None, None).is_ok()
                    && window.present_composition(0).is_ok()
                {
                    self.remote.mark_blank();
                }
            }
        }
    }
    pub fn remote_hide(&mut self) {
        #[cfg(feature = "independent-presenter")]
        {
            self.trace_remote(format_args!("hide shown={}", self.remote.shown()));
            if self.remote.shown() {
                self.remote_clear();
            }
            self.remote = Default::default();
            self.remote_trace = None;
        }
    }
    pub fn rebuild(
        &mut self,
        shared: &SharedGraphics,
        hwnd: isize,
        width: u32,
        height: u32,
        antialias: i32,
    ) -> i32 {
        self.clear();
        if width == 0 || height == 0 || !crate::window::is_current_thread_window(hwnd) {
            return E_INVALIDARG.0;
        }
        let Some(shared) = &shared.resources else {
            return E_POINTER.0;
        };
        code(
            WindowResources::create(shared, HWND(hwnd as *mut _), width, height, antialias)
                .map(|window| self.resources = Some(window)),
        )
    }
    pub fn resize(&mut self, width: u32, height: u32) -> i32 {
        if width == 0 || height == 0 {
            return E_INVALIDARG.0;
        }
        #[cfg(feature = "independent-presenter")]
        self.trace_remote(format_args!("resize {width}x{height}"));
        code(
            self.resources
                .as_mut()
                .ok_or_else(|| Error::from_hresult(E_POINTER))
                .and_then(|resource| {
                    #[cfg(feature = "independent-presenter")]
                    if self.remote.ready() {
                        return resource.stage_resize(width, height, self.remote_work);
                    }
                    #[cfg(feature = "independent-presenter")]
                    self.remote.invalidate_presentation();
                    resource.resize(width, height)
                }),
        )
    }
    pub fn clear(&mut self) {
        #[cfg(feature = "independent-presenter")]
        {
            self.trace_remote(format_args!(
                "release window resources shown={}",
                self.remote.shown()
            ));
            self.remote = Default::default();
            self.remote_trace = None;
        }
        #[cfg(feature = "vello-base")]
        {
            let _ = self.restore_native_presentation();
            self.vello = None;
        }
        self.resources = None;
    }
    pub fn handles(&self) -> WindowHandles {
        self.resources
            .as_ref()
            .map_or_else(WindowHandles::default, WindowResources::handles)
    }
}

impl Drop for WindowGraphics {
    fn drop(&mut self) {
        self.clear();
    }
}

#[cfg(feature = "vello-base")]
use weasel_core::render_backend::VelloGpuBackend;

#[cfg(feature = "vello-base")]
static VELLO_REQUESTED: std::sync::Mutex<Option<VelloGpuBackend>> = std::sync::Mutex::new(None);

pub fn set_vello_requested(enabled: bool, gpu_backend: &str) {
    #[cfg(feature = "vello-base")]
    {
        *VELLO_REQUESTED
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            enabled.then(|| VelloGpuBackend::from_config(Some(gpu_backend)));
        crate::render_diagnostics::request(enabled, gpu_backend);
    }
    #[cfg(not(feature = "vello-base"))]
    let _ = (enabled, gpu_backend);
}

#[cfg(feature = "vello-base")]
fn vello_requested() -> Option<VelloGpuBackend> {
    *VELLO_REQUESTED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(feature = "vello-base")]
fn disable_failed_vello(backend: VelloGpuBackend) {
    let mut requested = VELLO_REQUESTED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if *requested == Some(backend) {
        *requested = None;
    }
}

#[cfg(test)]
mod tests {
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
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, WS_POPUP,
        };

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
}

#[cfg(feature = "preview-pixel-test")]
pub mod pixel_test;

#[cfg(feature = "graphics")]
pub mod local;
