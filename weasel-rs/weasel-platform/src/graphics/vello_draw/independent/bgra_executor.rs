//! A single long-lived GPU executor for copy-based presentation. Per-connection
//! mapping owners do not initialize a GPU; connections may come and go freely.
use super::IndependentRenderer;
use std::{
    sync::{OnceLock, mpsc},
    thread,
    time::Duration,
};
use weasel_core::render_backend::VelloGpuBackend;
use weasel_ipc::render::wire::{FrameReady, Lease, RenderSnapshot};

type Pixels = Result<Option<(FrameReady, Vec<u8>)>, String>;
struct Job {
    backend: VelloGpuBackend,
    lease: Lease,
    snapshot: RenderSnapshot,
    result: mpsc::SyncSender<Pixels>,
}
const JOBS: usize = 4;
const TIMEOUT: Duration = Duration::from_secs(15);
static EXECUTOR: OnceLock<Option<mpsc::SyncSender<Job>>> = OnceLock::new();

fn compatible(active: VelloGpuBackend, requested: VelloGpuBackend) -> bool {
    requested == VelloGpuBackend::Auto || active == requested
}

fn start() -> Option<mpsc::SyncSender<Job>> {
    let (tx, rx) = mpsc::sync_channel::<Job>(JOBS);
    thread::Builder::new()
        .name("rabbit-shared-bgra-gpu".into())
        .spawn(move || {
            let mut renderer: Option<(VelloGpuBackend, IndependentRenderer)> = None;
            loop {
                let job = match rx.recv_timeout(Duration::from_secs(30)) {
                    Ok(job) => job,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        renderer = None;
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
                        let next = IndependentRenderer::new(job.backend)?;
                        renderer = Some((next.actual_backend(), next));
                    }
                    let (_, active) = renderer.as_mut().ok_or("missing shared renderer")?;
                    let Some(mut frame) = active.prepare(&job.snapshot, job.lease)? else {
                        return Ok(None);
                    };
                    let pixels = active.render_bgra(&mut frame)?;
                    Ok(Some((frame.metadata, pixels)))
                })();
                // A lost device must not be retained. Ordinary window hide/close
                // never reaches this path and does not destroy the cached device.
                if result.is_err() {
                    renderer = None;
                }
                let _ = job.result.send(result);
            }
        })
        .ok()?;
    Some(tx)
}

pub(super) fn render(backend: VelloGpuBackend, lease: Lease, snapshot: &RenderSnapshot) -> Pixels {
    let tx = EXECUTOR
        .get_or_init(start)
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
    fn auto_reuses_active_gpu_and_explicit_switch_does_not() {
        assert!(compatible(VelloGpuBackend::Dx12, VelloGpuBackend::Auto));
        assert!(compatible(VelloGpuBackend::Vulkan, VelloGpuBackend::Auto));
        assert!(compatible(VelloGpuBackend::Dx12, VelloGpuBackend::Dx12));
        assert!(!compatible(VelloGpuBackend::Dx12, VelloGpuBackend::Vulkan));
    }
}
