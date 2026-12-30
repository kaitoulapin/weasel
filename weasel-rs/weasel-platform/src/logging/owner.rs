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
