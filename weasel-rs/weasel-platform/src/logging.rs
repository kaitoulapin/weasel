//! Bounded diagnostic logging for owned processes. The injected text service
//! only enqueues diagnostics for its existing render-transport callback.
use crate::process::NamedMutex;
use rolling_file::{RollingConditionBasic, RollingFileAppender};
use std::{
    fs,
    io::{self, Write},
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    time::SystemTime,
};

#[cfg(any(feature = "logging", test))]
use std::time::Duration;

const MAX_BYTES: u64 = 1024 * 1024;
const HISTORY: usize = 3;
#[cfg(feature = "logging")]
const RETENTION: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const REPARSE_POINT: u32 = 0x400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Server,
    Renderer,
    Client,
}

impl Role {
    fn name(self) -> &'static str {
        match self {
            Self::Server => "server",
            Self::Renderer => "renderer",
            Self::Client => "client",
        }
    }
}

pub(crate) fn directory(root: &Path) -> PathBuf {
    root.join("rabbit-logs")
}

fn root() -> io::Result<PathBuf> {
    Ok(PathBuf::from(std::env::var_os("TEMP").ok_or(io::ErrorKind::NotFound)?).join("rime.weasel"))
}

fn usable_dir(root: &Path) -> io::Result<PathBuf> {
    let dir = directory(root);
    fs::create_dir_all(&dir)?;
    let metadata = fs::symlink_metadata(&dir)?;
    if !metadata.is_dir() || metadata.file_attributes() & REPARSE_POINT != 0 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(dir)
}

fn lease(dir: &Path, role: Role, session: u32) -> io::Result<Option<NamedMutex>> {
    // Stable identifier over the canonical directory: isolated test profiles
    // need independent leases even in the same Windows session. This is only
    // a coordination key, not a security identity.
    let canonical = dir.canonicalize()?.to_string_lossy().to_lowercase();
    let mut key = 0xcbf29ce484222325u64;
    for unit in canonical.encode_utf16() {
        key = (key ^ u64::from(unit)).wrapping_mul(0x100000001b3);
    }
    // A presence guard, not a blocking mutex. Global scope also serializes
    // stale-file cleanup in a different logon session.
    NamedMutex::try_create(
        &format!(
            r"Global\RabbitIME.Logging.{key:016x}.{}.{session}",
            role.name()
        )
        .encode_utf16()
        .collect::<Vec<_>>(),
    )
}

fn path(dir: &Path, role: Role, session: u32) -> PathBuf {
    dir.join(format!("{}-{session}.log", role.name()))
}

fn plain_file(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() && meta.file_attributes() & REPARSE_POINT == 0 => Ok(()),
        Ok(_) => Err(io::ErrorKind::PermissionDenied.into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

// The appender may keep appending when rotation fails (e.g. a locked
// archive). Fail closed at the byte budget; the library still owns rollover.
struct BoundedWriter {
    inner: RollingFileAppender<RollingConditionBasic>,
    bytes: u64,
    limit: u64,
}

impl Write for BoundedWriter {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let len = data.len() as u64;
        if len > self.limit {
            return Err(io::Error::other("log record exceeds file budget"));
        }
        if self.bytes.saturating_add(len) > self.limit {
            self.inner.rollover()?;
            self.bytes = 0;
        }
        let n = self.inner.write(data)?;
        self.bytes += n as u64;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

fn open_writer(path: &Path, bytes: u64) -> io::Result<BoundedWriter> {
    plain_file(path)?;
    for n in 1..=HISTORY {
        let mut rotated = path.as_os_str().to_owned();
        rotated.push(format!(".{n}"));
        plain_file(Path::new(&rotated))?;
    }
    let inner = RollingFileAppender::new(path, RollingConditionBasic::new(), HISTORY)?;
    let size = fs::metadata(path)?.len();
    Ok(BoundedWriter {
        inner,
        bytes: size,
        limit: bytes,
    })
}

#[cfg(any(feature = "logging", test))]
fn owned_file(name: &str) -> Option<(Role, u32)> {
    let (stem, suffix) = name.split_once('.')?;
    if !matches!(
        suffix,
        "log" | "log.1" | "log.2" | "log.3" | "state" | "state.tmp"
    ) {
        return None;
    }
    let (role, session) = stem.split_once('-')?;
    let role = match role {
        "server" => Role::Server,
        "renderer" => Role::Renderer,
        "client" if suffix.starts_with("log") => Role::Client,
        _ => return None,
    };
    let session: u32 = session.parse().ok()?;
    if stem != format!("{}-{session}", role.name()) {
        return None;
    }
    Some((role, session))
}

#[cfg(any(feature = "logging", test))]
fn cleanup(dir: &Path, current_session: u32, now: SystemTime, retention: Duration) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some((role, session)) = name.to_str().and_then(owned_file) else {
            continue;
        };
        if session == current_session {
            continue;
        }
        // Never delete a file belonging to a currently writing process.
        let Ok(Some(_lease)) = lease(dir, role, session) else {
            continue;
        };
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.is_file()
            && meta.file_attributes() & REPARSE_POINT == 0
            && meta
                .modified()
                .ok()
                .and_then(|time| now.duration_since(time).ok())
                .is_some_and(|age| age >= retention)
        {
            let _ = fs::remove_file(path);
        }
    }
}

#[cfg(feature = "logging")]
fn sanitized(message: &str) -> std::borrow::Cow<'_, str> {
    if message.len() <= 1000 && message.chars().all(|c| !c.is_control()) {
        return std::borrow::Cow::Borrowed(message);
    }
    std::borrow::Cow::Owned(
        message
            .chars()
            .take(1000)
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect(),
    )
}

#[cfg(feature = "logging")]
mod owner {
    use super::*;
    use std::sync::{Arc, Mutex, OnceLock};
    use tracing_appender::non_blocking::{ErrorCounter, NonBlockingBuilder, WorkerGuard};
    use tracing_subscriber::{
        filter::filter_fn, layer::SubscriberExt, prelude::*, util::SubscriberInitExt,
    };

    static SESSION_ID: OnceLock<u32> = OnceLock::new();

    pub struct Guard {
        _worker: WorkerGuard,
    }

    // The file writer, not WorkerGuard, owns the lease. Even if a bounded
    // shutdown wait expires, cleanup and a replacement logger cannot race it.
    struct OwnedWriter {
        inner: BoundedWriter,
        dropped: Arc<Mutex<Option<ErrorCounter>>>,
        priority_configured: bool,
        _lease: NamedMutex,
    }
    impl OwnedWriter {
        fn configure_priority(&mut self) {
            // Called only from the appender's actual writer thread, never
            // from the producer or the Windows text-service host.
            if !self.priority_configured {
                let _ = crate::process::lower_current_log_writer();
                self.priority_configured = true;
            }
        }
    }
    impl Write for OwnedWriter {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            self.configure_priority();
            self.inner.write(data)
        }
        fn flush(&mut self) -> io::Result<()> {
            self.configure_priority();
            self.inner.flush()
        }
    }
    impl Drop for OwnedWriter {
        fn drop(&mut self) {
            let dropped = self
                .dropped
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .as_ref()
                .map_or(0, ErrorCounter::dropped_lines);
            if dropped != 0 {
                let unix_ms = SystemTime::now()
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis();
                let line = format!(
                    "unix_ms={unix_ms} WARN rabbit: component=\"logging\" pid={} tid={:?} session={} dropped_lines={dropped}\n",
                    std::process::id(),
                    std::thread::current().id(),
                    SESSION_ID.get().copied().unwrap_or_default()
                );
                let _ = self.inner.write_all(line.as_bytes());
            }
            let _ = self.inner.flush();
        }
    }

    pub fn start(role: Role) -> io::Result<Guard> {
        start_in(role, &root()?)
    }

    /// Select an explicit log root for isolated diagnostics and benchmarks.
    pub fn start_in(role: Role, root: &Path) -> io::Result<Guard> {
        let session = crate::process::session_id()?;
        let _ = SESSION_ID.set(session);
        let dir = usable_dir(root)?;
        let lease = lease(&dir, role, session)?.ok_or(io::ErrorKind::AlreadyExists)?;
        if role == Role::Server {
            cleanup(&dir, session, SystemTime::now(), RETENTION);
        }
        let path = path(&dir, role, session);
        let dropped = Arc::new(Mutex::new(None));
        let writer = OwnedWriter {
            inner: open_writer(&path, MAX_BYTES)?,
            dropped: dropped.clone(),
            priority_configured: false,
            _lease: lease,
        };
        // tracing-appender may panic if its thread cannot be created. Logging
        // is best effort and must not prevent the input service from starting.
        let (writer, guard) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            NonBlockingBuilder::default()
                .buffered_lines_limit(1024)
                .lossy(true)
                .thread_name("rabbit-log")
                .finish(writer)
        }))
        .map_err(|_| io::Error::other("cannot start logging thread"))?;
        *dropped
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(writer.error_counter());
        let layer = tracing_subscriber::fmt::layer()
            .with_ansi(false)
            .with_thread_ids(true)
            .with_thread_names(true)
            .with_writer(writer)
            .with_filter(filter_fn(|meta| {
                (meta.target().starts_with("rabbit") || meta.target().starts_with("weasel_"))
                    && *meta.level() <= tracing::Level::INFO
            }));
        tracing_subscriber::registry()
            .with(layer)
            .try_init()
            .map_err(io::Error::other)?;
        event(role.name(), "logging initialized");
        Ok(Guard { _worker: guard })
    }

    pub fn event(component: &str, message: &str) {
        tracing::info!(target: "rabbit", component, pid = std::process::id(),
            session = SESSION_ID.get().copied().unwrap_or_default(),
            message = %sanitized(message));
    }
    pub fn warning(component: &str, message: &str) {
        tracing::warn!(target: "rabbit", component, pid = std::process::id(),
            session = SESSION_ID.get().copied().unwrap_or_default(),
            message = %sanitized(message));
    }
}

#[cfg(feature = "logging")]
pub use owner::{Guard, event, start, start_in, warning};

// TSF runs in an arbitrary host. No global subscriber, extra logging thread,
// blocking UI-thread disk writes, or unbounded allocation is allowed.
#[cfg(feature = "independent-presenter")]
mod client {
    use super::*;
    use std::sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    };

    const MAX_PENDING: usize = 64;
    const MAX_MESSAGE: usize = 512;
    struct Event {
        mode: u8,
        message: [u8; MAX_MESSAGE],
        len: usize,
        emitted: SystemTime,
        tid: std::thread::ThreadId,
    }
    impl Event {
        fn new(mode: u8, message: &str) -> Self {
            let mut event = Self {
                mode,
                message: [0; MAX_MESSAGE],
                len: 0,
                emitted: SystemTime::now(),
                tid: std::thread::current().id(),
            };
            for ch in message.chars() {
                let ch = if ch.is_control() { ' ' } else { ch };
                let mut units = [0; 4];
                let bytes = ch.encode_utf8(&mut units).as_bytes();
                if event.len + bytes.len() > MAX_MESSAGE {
                    break;
                }
                event.message[event.len..event.len + bytes.len()].copy_from_slice(bytes);
                event.len += bytes.len();
            }
            event
        }
        fn message(&self) -> &str {
            std::str::from_utf8(&self.message[..self.len]).unwrap_or_default()
        }
    }
    // Fixed storage: a DLL unloaded before the next callback must not leak
    // heap allocations belonging to a static queue.
    struct Queue {
        records: [Option<Event>; MAX_PENDING],
        len: usize,
    }
    impl Queue {
        const fn new() -> Self {
            Self {
                records: [const { None }; MAX_PENDING],
                len: 0,
            }
        }
    }

    static QUEUE: Mutex<Queue> = Mutex::new(Queue::new());
    static DROPPED: AtomicUsize = AtomicUsize::new(0);

    pub fn enqueue(mode: u8, message: &str) {
        if let Ok(mut queue) = QUEUE.try_lock()
            && queue.len < MAX_PENDING
        {
            let index = queue.len;
            queue.records[index] = Some(Event::new(mode, message));
            queue.len += 1;
        } else {
            DROPPED.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Called only by the already existing render transport callback.
    /// The named presence guard serializes short-lived writers across TIPs.
    pub fn flush() {
        if QUEUE.try_lock().map_or(true, |queue| queue.len == 0)
            && DROPPED.load(Ordering::Relaxed) == 0
        {
            return;
        }
        if let (Ok(root), Ok(session)) = (root(), crate::process::session_id()) {
            let _ = flush_inner(&root, session);
        }
    }

    fn flush_inner(root: &Path, session: u32) -> io::Result<()> {
        if QUEUE.try_lock().map_or(true, |queue| queue.len == 0)
            && DROPPED.load(Ordering::Relaxed) == 0
        {
            return Ok(());
        }
        let dir = usable_dir(root)?;
        let Some(_lease) = lease(&dir, Role::Client, session)? else {
            return Ok(());
        };
        let writer = open_writer(&path(&dir, Role::Client, session), MAX_BYTES)?;
        let events = match QUEUE.try_lock() {
            Ok(mut queue) => std::mem::replace(&mut *queue, Queue::new()),
            Err(_) => return Ok(()),
        };
        let dropped = DROPPED.swap(0, Ordering::Relaxed);
        // Never install a process-global subscriber in the host.
        let subscriber = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_max_level(tracing::Level::INFO)
            .with_writer(Mutex::new(writer))
            .finish();
        tracing::subscriber::with_default(subscriber, || {
            for event in events.records.into_iter().flatten() {
                let emitted_ms = event
                    .emitted
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis() as u64;
                tracing::info!(target: "rabbit::render_client", pid = std::process::id(),
                    session, mode = event.mode, tid = ?event.tid, emitted_ms,
                    message = %event.message());
            }
            if dropped != 0 {
                tracing::warn!(target: "rabbit::render_client", pid = std::process::id(),
                    session, dropped_lines = dropped);
            }
        });
        Ok(())
    }

    #[cfg(test)]
    #[test]
    fn client_queue_is_bounded_and_writes_only_scoped_events() {
        let root = tempfile::tempdir().unwrap();
        let session = std::process::id().wrapping_add(700_000);
        let message = "\u{1f600}\n".repeat(300);
        let event = Event::new(3, &message);
        assert!(event.message().len() <= MAX_MESSAGE && !event.message().contains('\n'));
        for _ in 0..MAX_PENDING + 16 {
            enqueue(3, "synthetic renderer fault");
        }
        flush_inner(root.path(), session).unwrap();
        let content =
            fs::read_to_string(path(&directory(root.path()), Role::Client, session)).unwrap();
        assert_eq!(content.lines().count(), MAX_PENDING + 1);
        assert!(content.contains("dropped_lines=16"));
        assert!(content.contains("synthetic renderer fault"));
        assert_eq!(QUEUE.lock().unwrap().len, 0);
    }
}

#[cfg(feature = "independent-presenter")]
pub(crate) use client::{enqueue as client_event, flush as flush_client_events};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotates_and_keeps_only_three_archives() {
        let root = tempfile::tempdir().unwrap();
        let path = path(root.path(), Role::Server, 1);
        let mut writer = open_writer(&path, 64).unwrap();
        for n in 0..100 {
            writer
                .write_all(format!("{n:03} {}\n", "x".repeat(40)).as_bytes())
                .unwrap();
        }
        writer.flush().unwrap();
        drop(writer);
        let files: Vec<_> = fs::read_dir(root.path()).unwrap().flatten().collect();
        assert_eq!(files.len(), HISTORY + 1);
        assert!(fs::read_to_string(&path).unwrap().contains("099"));
        assert!(
            files
                .iter()
                .all(|entry| entry.metadata().unwrap().len() <= 64)
        );
    }

    #[test]
    fn rotation_failure_does_not_append_past_limit() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = tempfile::tempdir().unwrap();
        let path = path(root.path(), Role::Server, 1);
        let archive = root.path().join("server-1.log.1");
        fs::write(&archive, b"locked").unwrap();
        let _lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(archive)
            .unwrap();
        let mut writer = open_writer(&path, 64).unwrap();
        writer.write_all(&[b'x'; 64]).unwrap();
        writer.flush().unwrap();
        assert!(writer.write_all(b"must not grow").is_err());
        assert!(fs::metadata(path).map_or(true, |meta| meta.len() <= 64));
    }

    #[cfg(feature = "logging")]
    #[test]
    fn saturated_async_writer_drops_instead_of_blocking_producer() {
        use std::sync::mpsc;
        struct Stall {
            entered: Option<mpsc::Sender<()>>,
            release: mpsc::Receiver<()>,
        }
        impl Write for Stall {
            fn write(&mut self, data: &[u8]) -> io::Result<usize> {
                if let Some(entered) = self.entered.take() {
                    entered.send(()).unwrap();
                    self.release.recv().unwrap();
                }
                Ok(data.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let (mut writer, guard) = tracing_appender::non_blocking::NonBlockingBuilder::default()
            .buffered_lines_limit(1)
            .lossy(true)
            .finish(Stall {
                entered: Some(entered_tx),
                release: release_rx,
            });
        writer.write_all(b"first\n").unwrap();
        entered_rx.recv_timeout(Duration::from_secs(3)).unwrap();
        writer.write_all(b"second\n").unwrap();
        writer.write_all(b"third\n").unwrap();
        assert_eq!(writer.error_counter().dropped_lines(), 1);
        release_tx.send(()).unwrap();
        drop(guard);
    }

    #[cfg(feature = "logging")]
    #[test]
    #[ignore = "advisory structured logging stress with bounded real files"]
    fn structured_logging_burst() {
        let root = tempfile::tempdir().unwrap();
        let path = path(root.path(), Role::Server, 1);
        let (writer, guard) = tracing_appender::non_blocking::NonBlockingBuilder::default()
            .lossy(true)
            .buffered_lines_limit(128)
            .finish(open_writer(&path, 16 * 1024).unwrap());
        let counter = writer.error_counter();
        let sub = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(writer)
            .finish();
        let began = std::time::Instant::now();
        tracing::subscriber::with_default(sub, || {
            for request in 0..20_000 {
                tracing::info!(target: "rabbit::stress", pid = std::process::id(),
                    session = 1, request, "synthetic diagnostic event");
            }
        });
        let elapsed = began.elapsed();
        drop(guard);
        let files: Vec<_> = fs::read_dir(root.path()).unwrap().flatten().collect();
        let size: u64 = files
            .iter()
            .map(|file| file.metadata().unwrap().len())
            .sum();
        assert!(files.len() <= HISTORY + 1 && size > 0);
        assert!(
            files
                .iter()
                .all(|file| file.metadata().unwrap().len() <= 16 * 1024)
        );
        println!(
            "logging_burst events=20000 elapsed_us={} dropped={} retained_files={} retained_bytes={size}",
            elapsed.as_micros(),
            counter.dropped_lines(),
            files.len()
        );
    }

    #[test]
    fn cleanup_only_recognized_inactive_sessions() {
        let root = tempfile::tempdir().unwrap();
        let session = std::process::id().wrapping_add(500_000);
        let active = session + 1;
        let old = session + 2;
        let _guard = lease(root.path(), Role::Renderer, active).unwrap().unwrap();
        let kept = path(root.path(), Role::Server, session);
        let live = path(root.path(), Role::Renderer, active);
        let expired = path(root.path(), Role::Server, old);
        let unknown = root.path().join("notes.log");
        for name in [&kept, &live, &expired, &unknown] {
            fs::write(name, b"x").unwrap();
        }
        cleanup(
            root.path(),
            session,
            SystemTime::now() + Duration::from_secs(1),
            Duration::ZERO,
        );
        assert!(kept.exists() && live.exists() && unknown.exists());
        assert!(!expired.exists());
    }
}
