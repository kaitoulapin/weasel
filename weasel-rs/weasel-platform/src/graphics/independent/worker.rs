//! Owns the two presentation resources on the dedicated rendering thread.
//! Bootstrap/peer authentication is intentionally separate; callers must not
//! treat untrusted protobuf integers as live handles.
use super::{IndependentRenderer, RendererBackend};
use crate::render_diagnostics::DrawingDevice;
use std::os::windows::io::{AsRawHandle, OwnedHandle};
use std::time::Duration;
use weasel_core::render_backend::VelloGpuBackend;
use weasel_ipc::render::wire::{
    FrameReady, Lease, RenderSnapshot, SLOT_COUNT, SurfaceOffer, TransportKind,
};
use weasel_render::vello_backend::GpuPresenter;
use windows_sys::Win32::System::Memory::{
    FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, UnmapViewOfFile,
};

struct Mapping {
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    length: usize,
    _handle: OwnedHandle,
}
impl Mapping {
    fn new(handle: OwnedHandle, length: usize) -> Result<Self, String> {
        // SAFETY: the kernel validates the file mapping handle and requested extent.
        let view = unsafe { MapViewOfFile(handle.as_raw_handle(), FILE_MAP_WRITE, 0, 0, length) };
        if view.Value.is_null() {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(Self {
            view,
            length,
            _handle: handle,
        })
    }
    fn copy(&mut self, bgra: &[u8]) -> Result<(), String> {
        if bgra.len() > self.length {
            return Err("frame exceeds mapped pixel slot".into());
        }
        // SAFETY: the map spans length writable bytes; the source is an independent
        // allocation. Slot lifecycle guarantees no process reads this slot while writing.
        unsafe {
            std::ptr::copy_nonoverlapping(bgra.as_ptr(), self.view.Value.cast(), bgra.len());
        }
        Ok(())
    }
}
impl Drop for Mapping {
    fn drop(&mut self) {
        // SAFETY: the view was successfully mapped and is owned exactly once.
        unsafe { UnmapViewOfFile(self.view) };
    }
}
enum Destination {
    Dx12 {
        presenter: Option<GpuPresenter>,
        handle: OwnedHandle,
    },
    Direct2d {
        presenter: Option<super::d2d::CompositionTarget>,
        handle: OwnedHandle,
    },
    Bgra(Mapping),
}
pub struct RemoteWorker {
    offer: SurfaceOffer,
    // Destroy surfaces and mappings before dropping the GPU/device owner.
    slots: [Destination; SLOT_COUNT],
    renderer: Option<IndependentRenderer>,
    backend: RendererBackend,
}
impl RemoteWorker {
    /// # Safety
    /// The authenticated producer bootstrap transferred exclusive ownership of
    /// two live handles of the advertised type; the peer obeys slot retirement.
    /// In DX12 mode these are actual DirectComposition surface handles.
    pub unsafe fn new(
        offer: SurfaceOffer,
        handles: [OwnedHandle; SLOT_COUNT],
        backend: RendererBackend,
    ) -> Result<Self, String> {
        if !offer.valid()
            || !offer
                .slots
                .iter()
                .zip(&handles)
                .all(|(slot, h)| slot.recipient_handle == h.as_raw_handle() as usize as u64)
        {
            return Err("invalid authenticated slot offer".into());
        }
        let kind = TransportKind::try_from(offer.kind).map_err(|_| "unknown transport")?;
        if kind == TransportKind::Dx12Surface
            && !matches!(
                backend,
                RendererBackend::Vello(VelloGpuBackend::Auto | VelloGpuBackend::Dx12)
            )
        {
            return Err("DX12 composition cannot use Vulkan".into());
        }
        if kind == TransportKind::D2dSurface && !matches!(backend, RendererBackend::Direct2d(_)) {
            return Err("D2D surface requires Direct2D renderer".into());
        }
        let mut slots = Vec::with_capacity(SLOT_COUNT);
        for (handle, slot) in handles.into_iter().zip(&offer.slots) {
            slots.push(match kind {
                TransportKind::Dx12Surface => Destination::Dx12 {
                    presenter: None,
                    handle,
                },
                TransportKind::D2dSurface => Destination::Direct2d {
                    presenter: None,
                    handle,
                },
                TransportKind::SharedBgra => Destination::Bgra(Mapping::new(
                    handle,
                    usize::try_from(slot.byte_capacity).map_err(|_| "mapping too large")?,
                )?),
                _ => return Err("unknown transport".into()),
            });
        }
        let slots = slots.try_into().map_err(|_| "incorrect slot count")?;
        let renderer = if kind == TransportKind::Dx12Surface {
            Some(IndependentRenderer::new(VelloGpuBackend::Dx12)?)
        } else if kind == TransportKind::D2dSurface {
            Some(IndependentRenderer::new_selected(backend)?)
        } else {
            None
        };
        Ok(Self {
            offer,
            slots,
            renderer,
            backend,
        })
    }
    /// Must be run for a RendererPool-issued exclusive rendering lease, never
    /// for a published slot. A rendering failure closes the worker generation.
    /// No result is published for a hidden frame.
    pub fn render(
        &mut self,
        lease: Lease,
        snapshot: &RenderSnapshot,
    ) -> Result<Option<(FrameReady, Option<DrawingDevice>)>, String> {
        let slot = self
            .slots
            .get_mut(lease.slot as usize)
            .ok_or("invalid slot")?;
        match slot {
            Destination::Dx12 { presenter, handle } => {
                let renderer = self.renderer.as_mut().ok_or("missing DX12 renderer")?;
                let Some(frame) = renderer.prepare(snapshot, lease)? else {
                    return Ok(None);
                };
                if !self.offer.supports_frame(&frame.metadata) {
                    return Err("invalid direct frame dimensions".into());
                }
                if presenter.is_none() {
                    // SAFETY: authenticated slot handle is owned by this destination and
                    // remains alive until after its presenter is destroyed.
                    *presenter = Some(unsafe {
                        renderer.open_surface(
                            handle.as_raw_handle(),
                            frame.metadata.width,
                            frame.metadata.height,
                        )
                    }?);
                }
                renderer.present(presenter.as_mut().ok_or("missing presenter")?, &frame)?;
                renderer.wait_for_gpu(Duration::from_secs(10))?;
                Ok(Some((frame.metadata, renderer.drawing_device())))
            }
            Destination::Direct2d { presenter, handle } => {
                let renderer = self.renderer.as_mut().ok_or("missing Direct2D renderer")?;
                let Some(mut frame) = renderer.prepare(snapshot, lease)? else {
                    return Ok(None);
                };
                frame.metadata.stride = 0;
                if !self.offer.supports_frame(&frame.metadata) {
                    return Err("invalid D2D composition frame dimensions".into());
                }
                if presenter.is_none() {
                    // SAFETY: authenticated surface handle outlives this slot's swap chain.
                    *presenter = Some(unsafe {
                        renderer.open_d2d_surface(
                            handle.as_raw_handle(),
                            frame.metadata.width,
                            frame.metadata.height,
                        )
                    }?);
                }
                renderer.present_d2d(
                    presenter.as_mut().ok_or("missing Direct2D presenter")?,
                    &frame,
                )?;
                Ok(Some((frame.metadata, renderer.drawing_device())))
            }
            Destination::Bgra(mapping) => {
                let Some((metadata, pixels, device)) =
                    super::executor::render(self.backend, lease, snapshot)?
                else {
                    return Ok(None);
                };
                if !self.offer.supports_frame(&metadata) {
                    return Err("frame exceeds mapped slot".into());
                }
                mapping.copy(&pixels)?;
                Ok(Some((metadata, device)))
            }
        }
    }
}
