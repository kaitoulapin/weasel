//! Tokio connection owner and dedicated rendering thread. The caller performs
//! authentication and handle bootstrap before invoking this entry point.
use super::{RemoteWorker, RendererBackend};
use crate::render_diagnostics::DrawingDevice;
use std::{os::windows::io::OwnedHandle, thread, time::Duration};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    sync::mpsc,
};
use weasel_ipc::render::{
    slots::RendererPool,
    transport::{Reader, Writer},
    wire::{Envelope, FrameReady, Lease, Payload, RenderSnapshot, SLOT_COUNT, SurfaceOffer},
};

const IO_TIMEOUT: Duration = Duration::from_secs(10);
const IDLE_TIMEOUT: Duration = Duration::from_secs(300);
const STOP_TIMEOUT: Duration = Duration::from_secs(2);

type Job = (Lease, RenderSnapshot);
type Completion = (
    Lease,
    Result<Option<(FrameReady, Option<DrawingDevice>)>, String>,
);

/// # Safety
/// The caller authenticated the peer and transferred ownership of exactly the
/// offered kernel handles with the advertised type. It must ensure the
/// presenting peer obeys the slot protocol.
pub async unsafe fn serve<R, W>(
    mut reader: Reader<R>,
    mut writer: Writer<W>,
    offer: SurfaceOffer,
    handles: [OwnedHandle; SLOT_COUNT],
    backend: RendererBackend,
) -> Result<(), String>
where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin,
{
    let mut pool = RendererPool::new(offer.clone()).map_err(|e| format!("{e:?}"))?;
    let stream = offer.stream.ok_or("missing stream")?;
    let copied_transport = offer.kind == weasel_ipc::render::wire::TransportKind::SharedBgra as i32;
    let (jobs_tx, mut jobs_rx) = mpsc::channel::<Job>(1);
    let (results_tx, mut results_rx) = mpsc::channel::<Completion>(1);
    // All native resources are initialized and dropped on this thread.
    let worker = thread::Builder::new()
        .name("rabbit-candidate-gpu".into())
        .spawn(move || {
            // SAFETY: authenticated bootstrap transfers the handles to this worker.
            let mut renderer = match unsafe { RemoteWorker::new(offer, handles, backend) } {
                Ok(renderer) => renderer,
                Err(error) => return Err(error),
            };
            while let Some((lease, snapshot)) = jobs_rx.blocking_recv() {
                let result = renderer.render(lease, &snapshot);
                let fatal = result.is_err();
                if results_tx.blocking_send((lease, result)).is_err() {
                    return Ok(());
                }
                if fatal {
                    return Err("render generation failed".into());
                }
            }
            Ok(())
        })
        .map_err(|e| e.to_string())?;
    // Reader owns its stream half; select cancellation never interrupts a
    // partial read and then resumes that half at an invalid packet boundary.
    let (incoming_tx, mut incoming_rx) = mpsc::channel(8);
    let input = tokio::spawn(async move {
        loop {
            let message = reader
                .receive(IDLE_TIMEOUT)
                .await
                .map_err(|e| format!("{e:?}"));
            let terminal = message.is_err();
            if incoming_tx.send(message).await.is_err() || terminal {
                break;
            }
        }
    });
    let mut busy = false;
    let mut first_snapshot = true;
    let mut published = None;
    let mut copied = None;
    let result = async {
        loop {
            if !busy && let Some(job) = pool.take_next() {
                jobs_tx.try_send(job).map_err(|e| format!("GPU job queue: {e}"))?;
                busy = true;
            }
            tokio::select! {
                message = incoming_rx.recv() => {
                    let payload = message.ok_or("render input disconnected")??.payload.ok_or("missing payload")?;
                    match payload {
                        Payload::Snapshot(value) => {
                            pool.submit(*value).map_err(|e| format!("{e:?}"))?;
                            if copied_transport && std::mem::take(&mut first_snapshot) {
                                crate::render_diagnostics::remote_requested();
                            }
                        },
                        Payload::Applied(value) => pool.applied(value).map_err(|e| format!("{e:?}"))?,
                        Payload::Release(value) => {
                            pool.release(value).map_err(|e| format!("{e:?}"))?;
                            if copied_transport && value.kind == weasel_ipc::render::wire::ReleaseKind::Discarded as i32
                                && published.is_some_and(|(lease, _, _, _)| Some(lease) == value.lease) {
                                copied = published;
                            }
                        }
                        Payload::CopyPresented(id) if copied_transport && id.stream == Some(stream) => {
                            if let Some((lease, gpu, renderer, device)) = copied
                                && lease.id == Some(id) {
                                use crate::render_diagnostics::{self, RenderStatusKind};
                                use weasel_ipc::render::wire::GpuApi;
                                if renderer == weasel_ipc::render::wire::RendererKind::Direct2d as i32 {
                                    render_diagnostics::presented(RenderStatusKind::Direct2dIndependent, device, "");
                                } else { match GpuApi::try_from(gpu) {
                                    Ok(GpuApi::Dx12) => render_diagnostics::presented(RenderStatusKind::VelloDx12Readback, device, weasel_render::vello_backend::algorithm_name()),
                                    Ok(GpuApi::Vulkan) => render_diagnostics::presented(RenderStatusKind::VelloVulkanReadback, device, weasel_render::vello_backend::algorithm_name()),
                                    _ => {}
                                }}
                            }
                        }
                        Payload::CopyRejected(value) if copied_transport && value.id.and_then(|id| id.stream) == Some(stream) => {
                            if let Some((lease, _, _, _)) = copied && lease.id == value.id {
                                use weasel_ipc::render::wire::CopyRejectReason;
                                let reason = match CopyRejectReason::try_from(value.reason) {
                                    Ok(CopyRejectReason::Geometry) => "Candidate frame geometry mismatch",
                                    _ => "Candidate frame presentation failed",
                                };
                                crate::render_diagnostics::vello_failed(reason);
                            }
                        }
                        Payload::Hide(value) => pool.hide(value).map_err(|e| format!("{e:?}"))?,
                        Payload::Close(value) if value == stream => return Ok(()),
                        _ => return Err("unexpected producer command".to_string()),
                    }
                }
                completion = results_rx.recv() => {
                    let (lease, result) = completion.ok_or("GPU worker stopped")?;
                    busy = false;
                    let result = result.inspect_err(|error| crate::render_diagnostics::vello_failed(error))?;
                    match result {
                        Some((frame, device)) if pool.complete(&frame).map_err(|e| format!("{e:?}"))? => {
                            published = frame.lease.map(|lease| (lease, frame.actual_gpu, frame.actual_renderer, device));
                            if copied_transport { crate::render_diagnostics::produced(); }
                            writer.send(&Envelope::new(Payload::Ready(frame)), IO_TIMEOUT).await.map_err(|e| format!("{e:?}"))?;
                        }
                        Some(_) => {}
                        None => pool.fail(lease).map_err(|e| format!("{e:?}"))?,
                    }
                }
            }
        }
    }.await;
    input.abort();
    drop(jobs_tx);
    drop(results_rx);
    // Never join a stalled graphics driver on the Tokio I/O thread, let the
    // owning renderer process exit. Normal exit drains and joins the thread.
    let deadline = std::time::Instant::now() + STOP_TIMEOUT;
    while !worker.is_finished() && std::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let stopped = if worker.is_finished() {
        worker.join().map_err(|_| "GPU thread panicked")?
    } else {
        Err("GPU thread failed to stop within deadline".into())
    };
    result.and(stopped)
}
