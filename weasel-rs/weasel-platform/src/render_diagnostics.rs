//! Read-only diagnostics for the last candidate frame presented by the server.
//! Bounded role snapshots are separate from logs and input IPC. The writer
//! coalesces state transitions off the input thread; a named presence guard
//! proves the recorded process is still alive.
use crate::process::NamedMutex;
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

const RECORD_LIMIT: u64 = 8192;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderStatusKind {
    Pending,
    Direct2d,
    Direct2dFallback,
    Direct2dIndependent,
    Direct2dIndependentComposition,
    VelloDx12Composition,
    VelloDx12Readback,
    VelloVulkanReadback,
    VelloVulkanComposition,
    Failed,
}

impl RenderStatusKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Direct2d => "d2d",
            Self::Direct2dFallback => "d2d-fallback",
            Self::Direct2dIndependentComposition => "d2d-independent-composition",
            Self::Direct2dIndependent => "d2d-independent",
            Self::VelloDx12Composition => "vello-dx12-composition",
            Self::VelloDx12Readback => "vello-dx12-readback",
            Self::VelloVulkanReadback => "vello-vulkan-readback",
            Self::VelloVulkanComposition => "vello-vulkan-composition",
            Self::Failed => "failed",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        [
            Self::Pending,
            Self::Direct2d,
            Self::Direct2dFallback,
            Self::Direct2dIndependent,
            Self::Direct2dIndependentComposition,
            Self::VelloDx12Composition,
            Self::VelloDx12Readback,
            Self::VelloVulkanReadback,
            Self::VelloVulkanComposition,
            Self::Failed,
        ]
        .into_iter()
        .find(|kind| kind.as_str() == value)
    }
}

/// Actual drawing device, independent of the presentation transport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawingDevice {
    Warp,
    Hardware,
    Software,
}
impl DrawingDevice {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Warp => "warp",
            Self::Hardware => "hardware",
            Self::Software => "software",
        }
    }
    fn parse(value: &str) -> Option<Self> {
        match value {
            "warp" => Some(Self::Warp),
            "hardware" => Some(Self::Hardware),
            "software" => Some(Self::Software),
            _ => None,
        }
    }
    #[cfg(feature = "vello-base")]
    pub(crate) fn from_vello(kind: weasel_render::vello_backend::wgpu::DeviceType) -> Option<Self> {
        use weasel_render::vello_backend::wgpu::DeviceType;
        match kind {
            DeviceType::Cpu => Some(Self::Software),
            DeviceType::IntegratedGpu | DeviceType::DiscreteGpu => Some(Self::Hardware),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenderStatus {
    pub kind: RenderStatusKind,
    pub drawing_device: Option<DrawingDevice>,
    pub detail: String,
    /// Queried from the live independent renderer, not a configured preference.
    pub process_priority: Option<String>,
}

fn journal(directory: &Path, session: u32) -> PathBuf {
    directory.join(format!("renderer-{session}.log"))
}

fn state_path(directory: &Path, session: u32, independent: bool) -> PathBuf {
    let role = if independent { "renderer" } else { "server" };
    directory
        .join("rabbit-logs")
        .join(format!("{role}-{session}.state"))
}

fn marker_name(session: u32, token: &str) -> Vec<u16> {
    format!(r"Local\Weasel.RenderStatus.{session}.{token}")
        .encode_utf16()
        .collect()
}

fn decode(line: &str) -> Option<(&str, bool, RenderStatus)> {
    let mut fields = line.splitn(5, '\t');
    let independent = match fields.next()? {
        "v1" => false,
        "v2-renderer" => true,
        _ => return None,
    };
    let token = fields.next()?;
    if token.is_empty()
        || token.len() > 80
        || !token.bytes().all(|b| b.is_ascii_digit() || b == b'-')
    {
        return None;
    }
    fields.next()?.parse::<u64>().ok()?;
    let kind = RenderStatusKind::parse(fields.next()?)?;
    let raw_detail = fields.next()?;
    // An optional prefix in the original detail field keeps v1/v2 records
    // readable by both old and new clients; no IPC or journal version changes.
    let (drawing_device, detail) = raw_detail
        .strip_prefix("drawing_device=")
        .and_then(|rest| rest.split_once("; "))
        .and_then(|(device, detail)| {
            DrawingDevice::parse(device).map(|device| (Some(device), detail))
        })
        .unwrap_or((None, raw_detail));
    Some((
        token,
        independent,
        RenderStatus {
            kind,
            drawing_device,
            detail: detail.to_owned(),
            process_priority: None,
        },
    ))
}

/// Read both role snapshots; a live renderer's priority is independent of
/// which role most recently published a frame. Keep a read-only fallback for
/// older builds that have no snapshots yet.
pub fn read(directory: &Path, session: u32) -> io::Result<Option<RenderStatus>> {
    let server = read_snapshot(directory, session, false)?;
    let renderer = read_snapshot(directory, session, true)?;
    let latest = [&server, &renderer]
        .into_iter()
        .filter_map(Option::as_ref)
        .max_by_key(|record| record.time);
    let Some(latest) = latest else {
        return read_legacy(directory, session);
    };
    if !NamedMutex::exists(&marker_name(session, &latest.token))? {
        return Ok(None);
    }
    let mut status = latest.status.clone();
    if let Some(renderer) = renderer {
        let marker = marker_name(session, &renderer.token);
        if NamedMutex::exists(&marker)? {
            let pid = renderer
                .token
                .split_once('-')
                .and_then(|(pid, _)| pid.parse().ok());
            let priority = pid.and_then(crate::process::priority_class_name);
            if NamedMutex::exists(&marker)? {
                status.process_priority = priority.map(str::to_owned);
            }
        }
    }
    Ok(Some(status))
}

struct Snapshot {
    token: String,
    time: u64,
    status: RenderStatus,
}

fn read_snapshot(
    directory: &Path,
    session: u32,
    independent: bool,
) -> io::Result<Option<Snapshot>> {
    let file = match File::open(state_path(directory, session, independent)) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut data = Vec::new();
    file.take(RECORD_LIMIT + 1).read_to_end(&mut data)?;
    if data.len() as u64 > RECORD_LIMIT {
        return Ok(None);
    }
    let Some(line) = std::str::from_utf8(&data)
        .ok()
        .and_then(|s| s.strip_suffix('\n'))
    else {
        return Ok(None);
    };
    if line.contains('\n') {
        return Ok(None);
    }
    let Some((token, role, status)) = decode(line) else {
        return Ok(None);
    };
    if role != independent {
        return Ok(None);
    }
    let Some(time) = line.split('\t').nth(2).and_then(|value| value.parse().ok()) else {
        return Ok(None);
    };
    Ok(Some(Snapshot {
        token: token.to_owned(),
        time,
        status,
    }))
}

fn read_legacy(directory: &Path, session: u32) -> io::Result<Option<RenderStatus>> {
    let mut file = match File::open(journal(directory, session)) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let end = file.metadata()?.len();
    let offset = end.saturating_sub(RECORD_LIMIT);
    file.seek(SeekFrom::Start(offset))?;
    let mut bytes = Vec::new();
    file.take(end - offset).read_to_end(&mut bytes)?;
    // Ignore a partially written record and any partial line at the beginning.
    let Some(last_end) = bytes.iter().rposition(|&byte| byte == b'\n') else {
        return Ok(None);
    };
    let previous = bytes[..last_end].iter().rposition(|&byte| byte == b'\n');
    if offset != 0 && previous.is_none() {
        return Ok(None);
    }
    let line = &bytes[previous.map_or(0, |i| i + 1)..last_end];
    let Ok(line) = std::str::from_utf8(line) else {
        return Ok(None);
    };
    let Some((token, _, mut status)) = decode(line) else {
        return Ok(None);
    };
    if !NamedMutex::exists(&marker_name(session, token))? {
        return Ok(None);
    }
    // A server may publish a more recent frame while the renderer is still
    // alive. Find its latest role-tagged record independently of frame state.
    for line in bytes[..last_end].rsplit(|&byte| byte == b'\n') {
        let Some((token, true, _)) = std::str::from_utf8(line).ok().and_then(decode) else {
            continue;
        };
        let marker = marker_name(session, token);
        if !NamedMutex::exists(&marker)? {
            continue;
        }
        let pid = token.split_once('-').and_then(|(pid, _)| pid.parse().ok());
        let priority = pid.and_then(crate::process::priority_class_name);
        if NamedMutex::exists(&marker)? {
            status.process_priority = priority.map(str::to_owned);
            break;
        }
    }
    Ok(Some(status))
}

#[cfg(any(feature = "vello-base", test))]
mod producer {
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

    fn record(
        path: &Path,
        token: &str,
        independent: bool,
        status: &RenderStatus,
    ) -> io::Result<()> {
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
        let marker = NamedMutex::try_create(&marker_name(session, &token))?.ok_or_else(|| {
            io::Error::new(io::ErrorKind::AlreadyExists, "renderer marker exists")
        })?;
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
            if changed
                || reporter.fallback.is_some()
                || reporter.last.kind == RenderStatusKind::Failed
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
}

#[cfg(feature = "vello-base")]
pub use producer::start;
#[cfg(feature = "independent-renderer")]
pub use producer::start_renderer;
#[cfg(feature = "vello-base")]
pub(crate) use producer::{direct2d, failed, presented, request, vello_failed};
#[cfg(feature = "independent-renderer")]
pub(crate) use producer::{produced, remote_requested};

#[cfg(test)]
mod tests {
    use super::producer::{direct2d, failed, presented, request, start, vello_failed};
    use super::{DrawingDevice, RenderStatus, RenderStatusKind, decode, read, state_path};
    use std::{
        thread,
        time::{Duration, Instant},
    };

    fn await_kind(
        directory: &std::path::Path,
        session: u32,
        kind: RenderStatusKind,
    ) -> RenderStatus {
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            if let Some(status) = read(directory, session).unwrap()
                && status.kind == kind
            {
                return status;
            }
            assert!(Instant::now() < deadline, "missing diagnostic {kind:?}");
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn independent_role_snapshots_select_latest_and_reject_dead_state() {
        let root = tempfile::tempdir().unwrap();
        let session = std::process::id().wrapping_add(600_000);
        let server_token = format!("{}-101", std::process::id());
        let renderer_token = format!("{}-102", std::process::id());
        let server = super::NamedMutex::try_create(&super::marker_name(session, &server_token))
            .unwrap()
            .unwrap();
        let renderer = super::NamedMutex::try_create(&super::marker_name(session, &renderer_token))
            .unwrap()
            .unwrap();
        let s = state_path(root.path(), session, false);
        let r = state_path(root.path(), session, true);
        std::fs::create_dir_all(s.parent().unwrap()).unwrap();
        std::fs::write(&s, format!("v1\t{server_token}\t20\td2d\tserver\n")).unwrap();
        std::fs::write(
            &r,
            format!("v2-renderer\t{renderer_token}\t30\td2d-independent\tremote\n"),
        )
        .unwrap();
        assert_eq!(
            read(root.path(), session).unwrap().unwrap().kind,
            RenderStatusKind::Direct2dIndependent
        );
        std::fs::write(
            &s,
            format!("v1\t{server_token}\t40\td2d-fallback\tserver\n"),
        )
        .unwrap();
        let state = read(root.path(), session).unwrap().unwrap();
        assert_eq!(state.kind, RenderStatusKind::Direct2dFallback);
        assert!(state.process_priority.is_some());
        drop(renderer);
        assert!(
            read(root.path(), session)
                .unwrap()
                .unwrap()
                .process_priority
                .is_none()
        );
        drop(server);
        assert!(read(root.path(), session).unwrap().is_none());
    }

    #[test]
    fn reads_old_records_and_new_device_prefix() {
        let (_, _, old) =
            decode("v2-renderer\t42-1\t10\td2d-independent-composition\tRenderer-owned HWND")
                .unwrap();
        assert_eq!(old.drawing_device, None);
        for device in [
            DrawingDevice::Warp,
            DrawingDevice::Hardware,
            DrawingDevice::Software,
        ] {
            let record = format!(
                "v2-renderer\t42-1\t10\td2d-independent-composition\tdrawing_device={}; Renderer-owned HWND",
                device.as_str()
            );
            let (_, _, status) = decode(&record).unwrap();
            assert_eq!(status.drawing_device, Some(device));
            assert_eq!(status.detail, old.detail);
        }
    }

    #[test]
    fn tracks_presented_frames_fallback_recovery_and_server_lifetime() {
        let root = tempfile::tempdir().unwrap();
        let session = 42;
        assert_eq!(read(root.path(), session).unwrap(), None);
        let guard = start(root.path(), session).unwrap();
        assert_eq!(
            await_kind(root.path(), session, RenderStatusKind::Pending).process_priority,
            None
        );
        request(false, "auto");
        direct2d(Some(DrawingDevice::Warp));
        assert_eq!(
            await_kind(root.path(), session, RenderStatusKind::Direct2d).drawing_device,
            Some(DrawingDevice::Warp)
        );
        request(true, "vulkan");
        await_kind(root.path(), session, RenderStatusKind::Pending);
        presented(
            RenderStatusKind::VelloVulkanReadback,
            Some(DrawingDevice::Hardware),
            "",
        );
        await_kind(root.path(), session, RenderStatusKind::VelloVulkanReadback);
        request(true, "dx12");
        vello_failed("adapter unavailable");
        direct2d(Some(DrawingDevice::Warp));
        let status = await_kind(root.path(), session, RenderStatusKind::Direct2dFallback);
        assert_eq!(status.detail, "adapter unavailable");
        assert_eq!(status.drawing_device, Some(DrawingDevice::Warp));
        let log = state_path(root.path(), session, false);
        let len = std::fs::metadata(&log).unwrap().len();
        for _ in 0..100 {
            direct2d(Some(DrawingDevice::Warp));
        }
        thread::sleep(Duration::from_millis(30));
        assert_eq!(std::fs::metadata(&log).unwrap().len(), len);
        request(true, "dx12");
        await_kind(root.path(), session, RenderStatusKind::Pending);
        presented(
            RenderStatusKind::VelloDx12Composition,
            Some(DrawingDevice::Hardware),
            "",
        );
        await_kind(root.path(), session, RenderStatusKind::VelloDx12Composition);
        presented(
            RenderStatusKind::VelloDx12Readback,
            Some(DrawingDevice::Software),
            "composition failed",
        );
        await_kind(root.path(), session, RenderStatusKind::VelloDx12Readback);
        for n in 0..500 {
            failed(&format!("present failed {n}"));
        }
        failed("present failed");
        await_kind(root.path(), session, RenderStatusKind::Failed);
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            if read(root.path(), session)
                .unwrap()
                .is_some_and(|status| status.detail == "present failed")
            {
                break;
            }
            assert!(Instant::now() < deadline, "latest state was not published");
            thread::sleep(Duration::from_millis(10));
        }
        assert!(!super::journal(root.path(), session).exists());
        assert!(std::fs::metadata(&log).unwrap().len() <= super::RECORD_LIMIT);
        assert_eq!(std::fs::read_dir(log.parent().unwrap()).unwrap().count(), 1);
        drop(guard);
        assert_eq!(read(root.path(), session).unwrap(), None);
    }
}
