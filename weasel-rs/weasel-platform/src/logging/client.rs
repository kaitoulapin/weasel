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
    if QUEUE.try_lock().map_or(true, |queue| queue.len == 0) && DROPPED.load(Ordering::Relaxed) == 0
    {
        return;
    }
    if let (Ok(root), Ok(session)) = (root(), crate::process::session_id()) {
        let _ = flush_inner(&root, session);
    }
}

fn flush_inner(root: &Path, session: u32) -> io::Result<()> {
    if QUEUE.try_lock().map_or(true, |queue| queue.len == 0) && DROPPED.load(Ordering::Relaxed) == 0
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
    let content = fs::read_to_string(path(&directory(root.path()), Role::Client, session)).unwrap();
    assert_eq!(content.lines().count(), MAX_PENDING + 1);
    assert!(content.contains("dropped_lines=16"));
    assert!(content.contains("synthetic renderer fault"));
    assert_eq!(QUEUE.lock().unwrap().len, 0);
}
