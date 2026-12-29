use std::{
    collections::VecDeque,
    ffi::{CStr, CString, c_char},
    fs::{self, OpenOptions},
    io::{self, Write},
    marker::PhantomData,
    rc::Rc,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    thread::{self, JoinHandle},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use crate::tray::TrayTarget;

// The Xmake final executable links the official WinSparkle SDK import library.
// A Rust static archive does not independently choose this SDK's location.
unsafe extern "C" {
    fn win_sparkle_set_registry_path(path: *const c_char);
    fn win_sparkle_set_langid(langid: u16);
    fn win_sparkle_set_appcast_url(url: *const c_char);
    fn win_sparkle_set_app_build_version(build: *const u16);
    fn win_sparkle_set_eddsa_public_key(pubkey: *const c_char) -> i32;
    fn win_sparkle_init();
    fn win_sparkle_cleanup();
    fn win_sparkle_check_update_with_ui();
    fn win_sparkle_set_error_callback(callback: Option<extern "C" fn()>);
    fn win_sparkle_set_did_find_update_callback(callback: Option<extern "C" fn()>);
    fn win_sparkle_set_did_not_find_update_callback(callback: Option<extern "C" fn()>);
    fn win_sparkle_set_update_dismissed_callback(callback: Option<extern "C" fn()>);
}

/// These are SDK-wide events, not per-request acknowledgements. Automatic
/// checks use the same callbacks. The SDK owns its dialogs and result text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateEvent {
    Found,
    NoUpdate,
    Error,
    Dismissed,
    CallReturned,
    Unavailable,
}

struct Mailbox {
    target: Option<TrayTarget>,
    queue: VecDeque<UpdateEvent>,
}

struct Events {
    mailbox: Mutex<Mailbox>,
    available: AtomicBool,
}

impl Events {
    fn new(target: TrayTarget) -> Self {
        Self {
            mailbox: Mutex::new(Mailbox {
                target: Some(target),
                queue: VecDeque::new(),
            }),
            available: AtomicBool::new(true),
        }
    }

    fn is_open(&self) -> bool {
        self.mailbox
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .target
            .is_some()
    }

    fn publish(&self, event: UpdateEvent) {
        let mut mailbox = self
            .mailbox
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if let Some(target) = mailbox.target {
            mailbox.queue.push_back(event);
            // PostMessage never calls desktop code synchronously. Closing
            // the mailbox takes the same lock before the HWND is released.
            target.wake();
        }
    }

    fn take(&self) -> VecDeque<UpdateEvent> {
        std::mem::take(
            &mut self
                .mailbox
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .queue,
        )
    }

    fn close(&self) {
        let mut mailbox = self
            .mailbox
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        mailbox.target = None;
        mailbox.queue.clear();
    }
}

static ROUTER: Mutex<Option<Weak<Events>>> = Mutex::new(None);
static LOG_LOCK: Mutex<()> = Mutex::new(());
const MAX_LOG_BYTES: u64 = 64 * 1024;

/// Sparse lifecycle events only; never include typed input or credentials.
/// Retain a bounded log even in ordinary Nightly builds without an ETW session.
pub fn log_event(message: &str) {
    crate::desktop::log(message);
    let _guard = LOG_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let write = || -> io::Result<()> {
        let directory = crate::desktop::log_dir()?;
        fs::create_dir_all(&directory)?;
        let path = directory.join("update-check.log");
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let line = format!("{timestamp} pid={} {message}\n", std::process::id());
        if line.len() as u64 > MAX_LOG_BYTES {
            return Err(io::Error::other("oversized update log message"));
        }
        let rotate = fs::metadata(&path)
            .is_ok_and(|metadata| metadata.len().saturating_add(line.len() as u64) > MAX_LOG_BYTES);
        let mut file = OpenOptions::new()
            .create(true)
            .write(true)
            .append(!rotate)
            .truncate(rotate)
            .open(path)?;
        file.write_all(line.as_bytes())
    };
    if let Err(error) = write() {
        crate::desktop::log(&format!("update log: {error}"));
    }
}

fn publish(event: UpdateEvent) {
    let owner = ROUTER
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .as_ref()
        .and_then(Weak::upgrade);
    if let Some(owner) = owner {
        owner.publish(event);
    }
}

extern "C" fn update_found() {
    publish(UpdateEvent::Found);
}
extern "C" fn update_not_found() {
    publish(UpdateEvent::NoUpdate);
}
extern "C" fn update_error() {
    publish(UpdateEvent::Error);
}
extern "C" fn update_dismissed() {
    publish(UpdateEvent::Dismissed);
}

/// The updater is isolated from the tray message loop. WinSparkle promises
/// async checks, but its lazy UI startup can block before the call returns.
/// All SDK calls (including initialization and cleanup) remain on one owner
/// thread; only owned requests and result events cross the boundary.
pub struct Updates {
    language: u16,
    events: Arc<Events>,
    requests: Option<SyncSender<CString>>,
    done: Receiver<()>,
    worker: Option<JoinHandle<()>>,
}

struct Sdk(PhantomData<Rc<()>>);

static INITIALIZED: AtomicBool = AtomicBool::new(false);

impl Sdk {
    fn new(
        language: u16,
        feed: &CStr,
        build_version: &str,
        public_key: &CStr,
        events: &Arc<Events>,
    ) -> io::Result<Self> {
        let version: Vec<u16> = build_version.encode_utf16().chain([0]).collect();
        if INITIALIZED.swap(true, Ordering::AcqRel) {
            return Err(io::Error::other("WinSparkle is already initialized"));
        }
        // SAFETY: the registry path, build version and public key are
        // NUL-terminated and copied by the SDK. The application owns the
        // only SDK instance, created and dropped on the updater owner thread.
        unsafe {
            win_sparkle_set_registry_path(c"Software\\Rime\\Weasel\\Updates".as_ptr());
            win_sparkle_set_langid(language);
            win_sparkle_set_app_build_version(version.as_ptr());
            if win_sparkle_set_eddsa_public_key(public_key.as_ptr()) != 1 {
                INITIALIZED.store(false, Ordering::Release);
                return Err(io::Error::other("invalid WinSparkle Ed25519 public key"));
            }
        }
        set_feed(feed);
        *ROUTER.lock().unwrap_or_else(|error| error.into_inner()) = Some(Arc::downgrade(events));
        // SAFETY: callbacks are static C functions registered before starting
        // the SDK. They only post owned events to the current live owner.
        unsafe {
            win_sparkle_set_error_callback(Some(update_error));
            win_sparkle_set_did_find_update_callback(Some(update_found));
            win_sparkle_set_did_not_find_update_callback(Some(update_not_found));
            win_sparkle_set_update_dismissed_callback(Some(update_dismissed));
            win_sparkle_init();
        }
        Ok(Self(PhantomData))
    }

    fn check(&self, feed: &CStr) {
        set_feed(feed);
        // SAFETY: this guard owns the initialized SDK on this thread.
        unsafe { win_sparkle_check_update_with_ui() };
    }
}

fn serve_checks(rx: Receiver<CString>, events: &Events, mut check: impl FnMut(&CStr)) {
    while let Ok(feed) = rx.recv() {
        if !events.is_open() {
            break;
        }
        check(&feed);
        events.publish(UpdateEvent::CallReturned);
    }
}

impl Updates {
    pub fn new(
        language: u16,
        feed: &CStr,
        build_version: &str,
        public_key: &CStr,
        target: TrayTarget,
    ) -> io::Result<Self> {
        let events = Arc::new(Events::new(target));
        let (requests, rx) = mpsc::sync_channel::<CString>(1);
        let (completed, done) = mpsc::sync_channel(1);
        let worker_events = events.clone();
        let feed = feed.to_owned();
        let version = build_version.to_owned();
        let key = public_key.to_owned();
        let worker = thread::Builder::new()
            .name("weasel-updater".into())
            .spawn(move || {
                match Sdk::new(language, &feed, &version, &key, &worker_events) {
                    Ok(sdk) => {
                        log_event("WinSparkle updater owner initialized");
                        serve_checks(rx, &worker_events, |feed| sdk.check(feed));
                        drop(sdk);
                    }
                    Err(error) => {
                        log_event(&format!("WinSparkle initialization: {error}"));
                        worker_events.available.store(false, Ordering::Release);
                        worker_events.publish(UpdateEvent::Unavailable);
                    }
                }
                let _ = completed.send(());
            })?;
        Ok(Self {
            language,
            events,
            requests: Some(requests),
            done,
            worker: Some(worker),
        })
    }

    pub fn language(&self) -> u16 {
        self.language
    }

    pub fn available(&self) -> bool {
        self.events.available.load(Ordering::Acquire)
    }

    pub fn take_events(&self) -> VecDeque<UpdateEvent> {
        self.events.take()
    }

    pub fn check(&self, feed: &CStr) -> io::Result<()> {
        let sender = self.requests.as_ref().ok_or(io::ErrorKind::BrokenPipe)?;
        sender
            .try_send(feed.to_owned())
            .map_err(|error| match error {
                mpsc::TrySendError::Full(_) => io::ErrorKind::WouldBlock.into(),
                mpsc::TrySendError::Disconnected(_) => io::ErrorKind::BrokenPipe.into(),
            })
    }
}

impl Drop for Updates {
    fn drop(&mut self) {
        self.events.close();
        // Closing the sender tells the owner to clean up. Do not let a
        // malfunctioning native UI prevent the IME from exiting/restarting.
        self.requests.take();
        if self.done.recv_timeout(Duration::from_secs(2)).is_ok() {
            if let Some(worker) = self.worker.take() {
                let _ = worker.join();
            }
        } else {
            log_event("WinSparkle worker did not stop promptly");
        }
    }
}

fn set_feed(feed: &CStr) {
    // SAFETY: SDK copies the terminated URL during the call.
    unsafe { win_sparkle_set_appcast_url(feed.as_ptr()) };
}

impl Drop for Sdk {
    fn drop(&mut self) {
        // Stop routing before touching the SDK. Even if a late callback
        // arrives during cleanup it cannot access a dropped desktop owner.
        *ROUTER.lock().unwrap_or_else(|error| error.into_inner()) = None;
        // SAFETY: unregister static callbacks and balance this owner's init.
        unsafe {
            win_sparkle_set_error_callback(None);
            win_sparkle_set_did_find_update_callback(None);
            win_sparkle_set_did_not_find_update_callback(None);
            win_sparkle_set_update_dismissed_callback(None);
            win_sparkle_cleanup();
        }
        INITIALIZED.store(false, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_worker_can_block_without_blocking_request_sender_or_event_mailbox() {
        let events = Arc::new(Events::new(TrayTarget::new(0)));
        let worker_events = events.clone();
        let (requests, rx) = mpsc::sync_channel(1);
        let (entered, entered_rx) = mpsc::sync_channel(1);
        let (release, release_rx) = mpsc::sync_channel(1);
        let (completed, done) = mpsc::sync_channel(1);
        let worker = thread::spawn(move || {
            serve_checks(rx, &worker_events, |feed| {
                assert_eq!(feed, c"http://localhost/test");
                entered.send(()).unwrap();
                release_rx.recv_timeout(Duration::from_secs(3)).unwrap();
                worker_events.publish(UpdateEvent::NoUpdate);
            });
            let _ = completed.send(());
        });
        let updates = Updates {
            language: 0x409,
            events: events.clone(),
            requests: Some(requests),
            done,
            worker: Some(worker),
        };
        updates.check(c"http://localhost/test").unwrap();
        entered_rx.recv_timeout(Duration::from_secs(3)).unwrap();
        assert!(updates.take_events().is_empty());
        // SDK callback while the owner is still in its native call.
        events.publish(UpdateEvent::Dismissed);
        assert_eq!(updates.take_events(), [UpdateEvent::Dismissed]);
        release.send(()).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        let mut results = Vec::new();
        while std::time::Instant::now() < deadline {
            results.extend(updates.take_events());
            if results.contains(&UpdateEvent::CallReturned) {
                break;
            }
            thread::yield_now();
        }
        assert_eq!(results, [UpdateEvent::NoUpdate, UpdateEvent::CallReturned]);
        drop(updates);
        events.publish(UpdateEvent::Error);
        assert!(events.take().is_empty()); // no stale HWND delivery on shutdown
    }
}
