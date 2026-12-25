//! A single long-lived GPU executor for copy-based presentation. Per-connection
//! mapping owners do not initialize a GPU; connections may come and go freely.
use super::{IndependentRenderer, RendererBackend};
use std::{
    sync::{OnceLock, mpsc},
    thread,
    time::Duration,
};
use weasel_core::render_backend::VelloGpuBackend;
use weasel_ipc::render::wire::{FrameReady, Lease, RenderSnapshot};

type Pixels = Result<Option<(FrameReady, Vec<u8>)>, String>;
struct Job {
    backend: RendererBackend,
    lease: Lease,
    snapshot: RenderSnapshot,
    result: mpsc::SyncSender<Pixels>,
}
const JOBS: usize = 4;
const TIMEOUT: Duration = Duration::from_secs(15);
static EXECUTOR: OnceLock<Option<mpsc::SyncSender<Job>>> = OnceLock::new();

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

fn start(initial: Option<RendererBackend>) -> Option<mpsc::SyncSender<Job>> {
    let (tx, rx) = mpsc::sync_channel::<Job>(JOBS);
    thread::Builder::new()
        .name("rabbit-shared-bgra-gpu".into())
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
            loop {
                let job = match rx.recv_timeout(Duration::from_secs(30)) {
                    Ok(job) => job,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        // Keep both backends' devices, pipelines and text caches
                        // resident. Trim only D2D's size-dependent surfaces.
                        if let Some((RendererBackend::Direct2d(_), active)) = renderer.as_mut() {
                            active.trim_idle_direct2d();
                        }
                        continue;
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                };
                let result = (|| {
                    if renderer
                        .as_ref()
                        .is_none_or(|(active, _)| !compatible(*active, job.backend))
                    {
                        // Destroy the previous device on this same STA before creating
                        // the next backend. Inactive sessions cannot accumulate devices.
                        renderer = None;
                        let next = IndependentRenderer::new_selected(job.backend)?;
                        renderer = Some((next.actual_backend(), next));
                    }
                    let (_, active) = renderer.as_mut().ok_or("missing shared renderer")?;
                    let Some(mut frame) = active.prepare(&job.snapshot, job.lease)? else {
                        return Ok(None);
                    };
                    match active.render_bgra(&mut frame) {
                        Ok(pixels) => Ok(Some((frame.metadata, pixels))),
                        Err(error) => {
                            // A rendering failure invalidates the device; a bad
                            // snapshot alone does not require GPU reinitialization.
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
    let tx = EXECUTOR
        .get_or_init(|| start(None))
        .as_ref()
        .ok_or("shared renderer unavailable")?;
    let (result, rx) = mpsc::sync_channel(1);
    tx.try_send(Job {
        backend,
        lease,
        snapshot: snapshot.clone(),
        result,
    })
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
            Direct2d(Default::default()),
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
