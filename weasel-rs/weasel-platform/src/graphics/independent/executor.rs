//! A single long-lived GPU executor for copy and persistent surface presentation. Per-connection
//! mapping owners do not initialize a GPU; connections may come and go freely.
use super::{IndependentRenderer, RendererBackend};
use std::{
    os::windows::io::{AsRawHandle, OwnedHandle},
    sync::{Arc, OnceLock, Weak, mpsc},
    thread,
    time::Duration,
};
use weasel_core::render_backend::VelloGpuBackend;
use weasel_ipc::render::wire::{FrameReady, Lease, RenderSnapshot};

use crate::render_diagnostics::DrawingDevice;
type Pixels = Result<Option<(FrameReady, Vec<u8>, Option<DrawingDevice>)>, String>;
struct Job {
    backend: RendererBackend,
    lease: Lease,
    snapshot: RenderSnapshot,
    result: mpsc::SyncSender<Pixels>,
    surface: Option<SurfaceRequest>,
}
#[derive(Clone)]
pub(super) struct SurfaceRequest {
    pub handle: Arc<OwnedHandle>,
    pub live: Weak<()>,
    pub capacity: (u32, u32),
}
enum Target {
    D2d(super::flexible_surface::FlexibleSurface),
    Dx12(weasel_render::vello_backend::GpuPresenter),
}
struct ActiveSurface {
    target: Target,
    request: SurfaceRequest,
}
enum Command {
    Render(Box<Job>),
    Reap,
}
const JOBS: usize = 4;
const TIMEOUT: Duration = Duration::from_secs(15);
static EXECUTOR: OnceLock<Option<mpsc::SyncSender<Command>>> = OnceLock::new();

fn compatible(active: RendererBackend, requested: RendererBackend) -> bool {
    active == requested
        || matches!(
            (active, requested),
            (
                RendererBackend::Vello(_),
                RendererBackend::Vello(VelloGpuBackend::Auto)
            )
        )
}

fn start(initial: Option<RendererBackend>) -> Option<mpsc::SyncSender<Command>> {
    let (tx, rx) = mpsc::sync_channel::<Command>(JOBS);
    thread::Builder::new()
        .name("rabbit-shared-gpu".into())
        .spawn(move || {
            let mut renderer: Option<(RendererBackend, IndependentRenderer)> =
                initial.and_then(|backend| {
                    match IndependentRenderer::new_selected(backend).and_then(|mut renderer| {
                        renderer.prewarm()?;
                        Ok(renderer)
                    }) {
                        Ok(renderer) => {
                            eprintln!(
                                "independent renderer prewarmed: {:?}",
                                renderer.actual_backend()
                            );
                            Some((renderer.actual_backend(), renderer))
                        }
                        Err(error) => {
                            eprintln!("independent renderer prewarm failed: {error}");
                            None
                        }
                    }
                });
            let mut surfaces: Vec<ActiveSurface> = Vec::new();
            loop {
                let command = match rx.recv_timeout(Duration::from_secs(30)) {
                    Ok(job) => job,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        surfaces.retain(|surface| surface.request.live.strong_count() > 0);
                        // Keep both backends' devices, pipelines and text caches
                        // resident. Trim only D2D's size-dependent surfaces.
                        if let Some((RendererBackend::Direct2d(_), active)) = renderer.as_mut() {
                            active.trim_idle_direct2d();
                        }
                        continue;
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                };
                surfaces.retain(|surface| surface.request.live.strong_count() > 0);
                let Command::Render(job) = command else {
                    continue;
                };
                let result = (|| {
                    if renderer
                        .as_ref()
                        .is_none_or(|(active, _)| !compatible(*active, job.backend))
                    {
                        // Destroy the previous device on this same STA before creating
                        // the next backend. Inactive sessions cannot accumulate devices.
                        surfaces.clear();
                        renderer = None;
                        let next = IndependentRenderer::new_selected(job.backend)?;
                        renderer = Some((next.actual_backend(), next));
                    }
                    let (_, active) = renderer.as_mut().ok_or("missing shared renderer")?;
                    let Some(mut frame) = active.prepare(&job.snapshot, job.lease)? else {
                        return Ok(None);
                    };
                    if let Some(request) = job.surface.as_ref() {
                        if request.live.strong_count() == 0 {
                            return Err("surface connection closed".into());
                        }
                        if frame.metadata.width > request.capacity.0
                            || frame.metadata.height > request.capacity.1
                        {
                            return Err("surface capacity exceeded".into());
                        }
                        frame.metadata.stride = 0;
                        let index = if let Some(index) = surfaces
                            .iter()
                            .position(|s| Arc::ptr_eq(&s.request.handle, &request.handle))
                        {
                            index
                        } else {
                            // The authenticated resource outlives its native target in ActiveSurface.
                            let target = match job.backend {
                                RendererBackend::Direct2d(_) => Target::D2d(
                                    active.open_flexible(&request.handle, request.capacity)?,
                                ),
                                // SAFETY: ActiveSurface retains the authenticated live handle until after the native target drops.
                                RendererBackend::Vello(_) => Target::Dx12(unsafe {
                                    active.open_surface(
                                        request.handle.as_raw_handle(),
                                        request.capacity.0,
                                        request.capacity.1,
                                    )
                                }?),
                            };
                            surfaces.push(ActiveSurface {
                                target,
                                request: request.clone(),
                            });
                            surfaces.len() - 1
                        };
                        let result = match &mut surfaces[index].target {
                            Target::D2d(target) => active.present_flexible(target, &frame),
                            Target::Dx12(target) => active
                                .present_retained(target, &frame, request.capacity)
                                .and_then(|_| active.wait_for_gpu(Duration::from_secs(10))),
                        };
                        if let Err(error) = result {
                            surfaces.clear();
                            renderer = None;
                            return Err(error);
                        }
                        return Ok(Some((frame.metadata, Vec::new(), active.drawing_device())));
                    }
                    match active.render_bgra(&mut frame) {
                        Ok(pixels) => Ok(Some((frame.metadata, pixels, active.drawing_device()))),
                        Err(error) => {
                            // A rendering failure invalidates the device; a bad
                            // snapshot alone does not require GPU reinitialization.
                            surfaces.clear();
                            renderer = None;
                            Err(error)
                        }
                    }
                })();
                let _ = job.result.send(result);
            }
        })
        .ok()?;
    Some(tx)
}

pub(super) fn prewarm(backend: RendererBackend) {
    let _ = EXECUTOR.get_or_init(|| start(Some(backend)));
}

pub(super) fn render(backend: RendererBackend, lease: Lease, snapshot: &RenderSnapshot) -> Pixels {
    render_job(backend, lease, snapshot, None)
}
pub(super) fn render_surface(
    backend: RendererBackend,
    lease: Lease,
    snapshot: &RenderSnapshot,
    surface: SurfaceRequest,
) -> Result<Option<(FrameReady, Option<DrawingDevice>)>, String> {
    render_job(backend, lease, snapshot, Some(surface))
        .map(|value| value.map(|(metadata, _, device)| (metadata, device)))
}
pub(super) fn reap_surfaces() {
    if let Some(Some(tx)) = EXECUTOR.get() {
        let _ = tx.try_send(Command::Reap);
    }
}
fn render_job(
    backend: RendererBackend,
    lease: Lease,
    snapshot: &RenderSnapshot,
    surface: Option<SurfaceRequest>,
) -> Pixels {
    let tx = EXECUTOR
        .get_or_init(|| start(None))
        .as_ref()
        .ok_or("shared renderer unavailable")?;
    let (result, rx) = mpsc::sync_channel(1);
    tx.try_send(Command::Render(Box::new(Job {
        backend,
        lease,
        snapshot: snapshot.clone(),
        result,
        surface,
    })))
    .map_err(|error| format!("shared GPU queue: {error}"))?;
    rx.recv_timeout(TIMEOUT)
        .map_err(|error| format!("shared GPU result: {error}"))?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn startup_mode_selects_only_the_configured_device() {
        use RendererBackend::{Direct2d, Vello};
        use VelloGpuBackend::{Auto, Dx12, Vulkan};
        use weasel_core::render_backend::D2dDevicePreference::{CpuFirst, GpuFirst};
        for (mode, expected) in [
            (0, None),
            (1, Some(Direct2d(GpuFirst))),
            (2, Some(Vello(Auto))),
            (3, Some(Vello(Dx12))),
            (4, Some(Vello(Vulkan))),
            (5, Some(Direct2d(GpuFirst))),
            (6, Some(Vello(Auto))),
            (7, Some(Vello(Dx12))),
            (8, Some(Vello(Vulkan))),
            (9, Some(Direct2d(CpuFirst))),
            (10, Some(Direct2d(CpuFirst))),
            (11, None),
        ] {
            assert_eq!(RendererBackend::from_render_mode(mode), expected);
        }
    }
    #[test]
    fn auto_reuses_only_active_vello_gpu_and_explicit_switch_does_not() {
        use RendererBackend::{Direct2d, Vello};
        use VelloGpuBackend::{Auto, Dx12, Vulkan};
        assert!(!compatible(
            Direct2d(weasel_core::render_backend::D2dDevicePreference::GpuFirst),
            Direct2d(weasel_core::render_backend::D2dDevicePreference::CpuFirst)
        ));
        assert!(compatible(Vello(Dx12), Vello(Auto)));
        assert!(compatible(Vello(Vulkan), Vello(Auto)));
        assert!(compatible(Vello(Dx12), Vello(Dx12)));
        assert!(!compatible(Vello(Dx12), Vello(Vulkan)));
        assert!(!compatible(Vello(Vulkan), Vello(Dx12)));
        assert!(!compatible(Direct2d(Default::default()), Vello(Auto)));
        assert!(!compatible(Vello(Dx12), Direct2d(Default::default())));
        assert!(compatible(
            Direct2d(Default::default()),
            Direct2d(Default::default())
        ));
    }
}
