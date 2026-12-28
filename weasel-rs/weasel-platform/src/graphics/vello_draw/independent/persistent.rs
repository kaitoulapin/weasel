//! Persistent surface streams serialize frame submissions. The OS, not the
//! presenter, owns swap-chain/texture retirement. No pixel slots are leased.
use super::{
    RendererBackend,
    executor::{self, SurfaceRequest},
};
use std::{os::windows::io::OwnedHandle, sync::Arc, time::Duration};
use tokio::io::{AsyncRead, AsyncWrite};
use weasel_core::render_backend::VelloGpuBackend;
use weasel_ipc::render::{
    persistent::PersistentStream,
    transport::{Reader, Writer},
    wire::{Envelope, Lease, Payload, SurfaceOffer},
};
const TIMEOUT: Duration = Duration::from_secs(15);
struct Lifetime(Option<Arc<()>>);
impl Drop for Lifetime {
    fn drop(&mut self) {
        self.0.take();
        executor::reap_surfaces();
    }
}
pub(super) async fn serve<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
    mut reader: Reader<R>,
    mut writer: Writer<W>,
    offer: SurfaceOffer,
    handle: OwnedHandle,
    backend: RendererBackend,
) -> Result<(), String> {
    let size = offer.extent.ok_or("missing surface extent")?;
    let stream = offer.stream.ok_or("missing stream")?;
    let live = Lifetime(Some(Arc::new(())));
    let request = SurfaceRequest {
        handle: Arc::new(handle),
        live: Arc::downgrade(live.0.as_ref().unwrap()),
        capacity: (size.width, size.height),
    };
    let backend = match backend {
        RendererBackend::Vello(_) => RendererBackend::Vello(VelloGpuBackend::Dx12),
        backend => backend,
    };
    let mut state = PersistentStream::new(offer).map_err(|e| format!("{e:?}"))?;
    let mut submitted_device = None;
    loop {
        let payload = reader
            .receive(Duration::from_secs(30))
            .await
            .map_err(|e| format!("{e:?}"))?
            .payload
            .ok_or("missing payload")?;
        match payload {
            Payload::Snapshot(snapshot) => {
                let first = !state.started();
                let id = state.request(&snapshot).map_err(|e| format!("{e:?}"))?;
                if first {
                    crate::render_diagnostics::remote_requested();
                }
                let request = request.clone();
                let (metadata, device) = tokio::task::spawn_blocking(move || {
                    executor::render_surface(
                        backend,
                        Lease {
                            id: Some(id),
                            slot: 0,
                        },
                        &snapshot,
                        request,
                    )
                })
                .await
                .map_err(|e| e.to_string())?
                .inspect_err(|e| crate::render_diagnostics::vello_failed(e))?
                .ok_or("hidden surface snapshot")?;
                state.complete(&metadata).map_err(|e| format!("{e:?}"))?;
                submitted_device = device;
                crate::render_diagnostics::produced();
                writer
                    .send(&Envelope::new(Payload::Ready(metadata)), TIMEOUT)
                    .await
                    .map_err(|e| format!("{e:?}"))?;
            }
            Payload::SurfacePresented(id)
                if state.presented(id).map_err(|e| format!("{e:?}"))? =>
            {
                use crate::render_diagnostics::{self, RenderStatusKind};
                render_diagnostics::presented(
                    match backend {
                        RendererBackend::Direct2d(_) => {
                            RenderStatusKind::Direct2dIndependentComposition
                        }
                        RendererBackend::Vello(_) => RenderStatusKind::VelloDx12Composition,
                    },
                    submitted_device,
                    if matches!(backend, RendererBackend::Vello(_)) {
                        weasel_render::vello_backend::algorithm_name()
                    } else {
                        ""
                    },
                );
            }
            Payload::SurfacePresented(_) => {}
            Payload::CopyRejected(value) if value.id.and_then(|id| id.stream) == Some(stream) => {
                return Err("surface presentation rejected".into());
            }
            Payload::SurfaceHeartbeat(value) if state.heartbeat(value) => {}
            Payload::Close(value) if value == stream => return Ok(()),
            _ => return Err("unexpected persistent surface command".into()),
        }
    }
}
