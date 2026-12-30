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
mod owner;

#[cfg(feature = "logging")]
pub use owner::{Guard, event, start, start_in, warning};

// TSF runs in an arbitrary host. No global subscriber, extra logging thread,
// blocking UI-thread disk writes, or unbounded allocation is allowed.
#[cfg(feature = "independent-presenter")]
mod client;

#[cfg(feature = "independent-presenter")]
pub(crate) use client::{enqueue as client_event, flush as flush_client_events};

#[cfg(test)]
mod tests;
