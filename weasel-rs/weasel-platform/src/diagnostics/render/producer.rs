use super::*;
use std::{
    fs,
    os::windows::fs::MetadataExt,
    sync::{Arc, Mutex, mpsc},
    thread::{self, JoinHandle},
    time::{SystemTime, UNIX_EPOCH},
};

struct Reporter {
    tx: mpsc::SyncSender<()>,
    pending: Arc<Mutex<Option<RenderStatus>>>,
    last: RenderStatus,
    request: Option<(bool, String)>,
    fallback: Option<String>,
}

static REPORTER: Mutex<Option<Reporter>> = Mutex::new(None);

fn with_reporter(action: impl FnOnce(&mut Reporter)) {
    if let Some(reporter) = REPORTER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_mut()
    {
        action(reporter);
    }
}

impl Reporter {
    fn publish(&mut self, kind: RenderStatusKind, detail: &str) {
        self.publish_device(kind, None, detail);
    }

    fn publish_device(
        &mut self,
        kind: RenderStatusKind,
        drawing_device: Option<DrawingDevice>,
        detail: &str,
    ) {
        if self.last.kind == kind
            && self.last.drawing_device == drawing_device
            && self.last.detail == detail
        {
            return;
        }
        let status = RenderStatus {
            kind,
            drawing_device,
            detail: detail.to_owned(),
            process_priority: None,
        };
        #[cfg(feature = "logging")]
        if matches!(
            status.kind,
            RenderStatusKind::Failed | RenderStatusKind::Direct2dFallback
        ) {
            crate::logging::warning(
                "render",
                &format!("{}: {}", status.kind.as_str(), status.detail),
            );
        }
        *self
            .pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(status.clone());
        let _ = self.tx.try_send(());
        self.last = status;
    }
}

fn record(path: &Path, token: &str, independent: bool, status: &RenderStatus) -> io::Result<()> {
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64;
    // Bound the one-line diagnostic and exclude control characters.
    let detail: String = status
        .detail
        .chars()
        .take(1000)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let detail = match status.drawing_device {
        Some(device) => format!("drawing_device={}; {detail}", device.as_str()),
        None => detail,
    };
    let version = if independent { "v2-renderer" } else { "v1" };
    let line = format!(
        "{version}\t{token}\t{time}\t{}\t{detail}\n",
        status.kind.as_str()
    );
    let tmp = path.with_extension("state.tmp");
    for name in [path, tmp.as_path()] {
        match fs::symlink_metadata(name) {
            Ok(meta) if !meta.is_file() || meta.file_attributes() & 0x400 != 0 => {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    fs::write(&tmp, line.as_bytes())?;
    fs::rename(tmp, path)
}

pub struct DiagnosticsGuard {
    worker: Option<JoinHandle<()>>,
}

impl Drop for DiagnosticsGuard {
    fn drop(&mut self) {
        // Disconnect before joining. The liveness marker stays owned until
        // the journal's final queued record has been flushed.
        REPORTER
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// Only the real desktop server opts in; settings previews and render tests
/// never publish a production record unless explicitly instrumented.
pub fn start(directory: &Path, session: u32) -> io::Result<DiagnosticsGuard> {
    start_with_role(directory, session, false)
}

#[cfg(feature = "independent-renderer")]
pub fn start_renderer(directory: &Path, session: u32) -> io::Result<DiagnosticsGuard> {
    start_with_role(directory, session, true)
}

fn start_with_role(
    directory: &Path,
    session: u32,
    independent: bool,
) -> io::Result<DiagnosticsGuard> {
    let mut reporter = REPORTER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if reporter.is_some() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "renderer diagnostics active",
        ));
    }
    let path = state_path(directory, session, independent);
    let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(dir)?;
    let meta = fs::symlink_metadata(dir)?;
    if !meta.is_dir() || meta.file_attributes() & 0x400 != 0 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let token = format!(
        "{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    );
    let marker = NamedMutex::try_create(&marker_name(session, &token))?
        .ok_or_else(|| io::Error::new(io::ErrorKind::AlreadyExists, "renderer marker exists"))?;
    let initial = RenderStatus {
        kind: RenderStatusKind::Pending,
        drawing_device: None,
        detail: String::new(),
        process_priority: None,
    };
    // A fresh process starts with an unambiguous, live pending state.
    record(&path, &token, independent, &initial)?;
    let pending = Arc::new(Mutex::new(None::<RenderStatus>));
    let worker_pending = pending.clone();
    let (tx, rx) = mpsc::sync_channel(1);
    let worker = thread::Builder::new()
        .name("renderer-diagnostics".into())
        .spawn(move || {
            let _marker = marker;
            while rx.recv().is_ok() {
                let status = worker_pending
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .take();
                if let Some(status) = status
                    && record(&path, &token, independent, &status).is_err()
                {
                    break;
                }
            }
        })?;
    *reporter = Some(Reporter {
        tx,
        pending,
        last: initial,
        request: None,
        fallback: None,
    });
    Ok(DiagnosticsGuard {
        worker: Some(worker),
    })
}

pub(crate) fn request(enabled: bool, gpu: &str) {
    with_reporter(|reporter| {
        let changed = reporter
            .request
            .as_ref()
            .is_none_or(|(old, api)| *old != enabled || (enabled && api != gpu));
        if changed || reporter.fallback.is_some() || reporter.last.kind == RenderStatusKind::Failed
        {
            reporter.request = Some((enabled, gpu.to_owned()));
            reporter.fallback = None;
            reporter.publish(RenderStatusKind::Pending, "");
        }
    });
}

#[cfg(feature = "independent-renderer")]
pub(crate) fn remote_requested() {
    with_reporter(|reporter| reporter.publish(RenderStatusKind::Pending, ""));
}
#[cfg(feature = "independent-renderer")]
pub(crate) fn produced() {
    with_reporter(|reporter| {
        if reporter.last.kind == RenderStatusKind::Pending {
            reporter.publish(
                RenderStatusKind::Pending,
                "Rendered frame; waiting for TSF presentation acknowledgement",
            );
        }
    });
}

pub(crate) fn vello_failed(detail: &str) {
    with_reporter(|reporter| {
        reporter.fallback = Some(detail.to_owned());
        reporter.publish(RenderStatusKind::Failed, detail);
    });
}

pub(crate) fn direct2d(device: Option<DrawingDevice>) {
    with_reporter(|reporter| {
        if let Some(detail) = reporter.fallback.clone() {
            reporter.publish_device(RenderStatusKind::Direct2dFallback, device, &detail);
        } else {
            reporter.publish_device(RenderStatusKind::Direct2d, device, "");
        }
    });
}

pub(crate) fn presented(kind: RenderStatusKind, device: Option<DrawingDevice>, detail: &str) {
    with_reporter(|reporter| {
        reporter.fallback = None;
        reporter.publish_device(kind, device, detail);
    });
}

pub(crate) fn failed(detail: &str) {
    with_reporter(|reporter| reporter.publish(RenderStatusKind::Failed, detail));
}
