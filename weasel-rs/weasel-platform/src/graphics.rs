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

pub use crate::ffi::graphics::bridge;

use bridge::{SharedHandles, WindowHandles};
mod d2d;
mod external;
pub(crate) use external::{ExternalPresenter, new_external_presenter, renderer_owned_mode};
mod icon;
mod recovery;
#[cfg(any(feature = "remote-transport", all(test, feature = "vello-base")))]
mod remote;
mod text;
#[cfg(feature = "vello-base")]
mod vello;
pub(crate) use d2d::create_path;
pub(crate) use recovery::{recovery_plan, removed_reason};
pub(crate) use text::highlight_overflow;
pub(crate) use text::{TextGraphics, line_metrics, new_text_graphics};
#[cfg(feature = "independent-renderer")]
pub mod independent;

fn code(result: Result<()>) -> i32 {
    result.map_or_else(|e| e.code().0, |_| 0)
}
fn raw<T: Interface>(value: &T) -> usize {
    value.as_raw() as usize
}

mod device;
mod surface;
mod window;
#[cfg(test)]
use device::D2D_FACTORY_OPTIONS;
use device::SharedResources;
#[cfg(feature = "independent-renderer")]
use device::actual_d2d_device;
#[cfg(all(test, feature = "vello-base"))]
use device::create_direct3d_device_for;
#[cfg(feature = "independent-renderer")]
use device::create_independent_direct3d_device;
pub use device::{SharedGraphics, new_shared_graphics};
#[cfg(any(feature = "independent-renderer", all(test, feature = "vello-base")))]
use surface::BackBuffer;
#[cfg(feature = "independent-presenter")]
use surface::independent_surface_capacity;
use surface::{D2dDrawing, WindowResources};
#[cfg(feature = "vello-base")]
use weasel_core::render_backend::VelloGpuBackend;
pub use window::{
    WindowGraphics, independent_remote_mode, new_window_graphics, strict_remote_mode,
};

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
mod tests;

#[cfg(feature = "preview-pixel-test")]
pub mod pixel_test;

#[cfg(feature = "graphics")]
pub mod local;

#[cfg(feature = "native-bridge")]
pub(crate) mod tip;
