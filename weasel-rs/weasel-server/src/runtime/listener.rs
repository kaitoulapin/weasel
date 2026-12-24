//! Cancellation, completion, and thread ownership. The Windows UI thread
//! must service synchronous sent messages during shutdown, not posted ones.

use std::{
    io,
    os::windows::io::{AsHandle, OwnedHandle},
    sync::{Arc, Mutex, mpsc},
    thread::{self, JoinHandle},
};

use weasel_ipc::server::Cancellation;
use weasel_platform::window::wait_with_sent_messages;

pub(super) struct Listener {
    stop: Arc<Cancellation>,
    wait_handle: OwnedHandle,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl Listener {
    pub(super) fn spawn(run: impl FnOnce(&Cancellation) + Send + 'static) -> io::Result<Self> {
        let stop = Arc::new(Cancellation::new()?);
        let worker_stop = Arc::clone(&stop);
        // Do not enter native code until the independently owned wait handle
        // is available. This lets resource-exhaustion failure join safely
        // without dispatching native window messages from the start path.
        let (ready, start) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("weasel-ipc-listener".into())
            .spawn(move || {
                if start.recv().is_ok() {
                    run(&worker_stop);
                }
            })?;
        let wait_handle = match worker.as_handle().try_clone_to_owned() {
            Ok(handle) => handle,
            Err(error) => {
                drop(ready);
                let _ = worker.join();
                return Err(error);
            }
        };
        if ready.send(()).is_err() {
            let _ = worker.join();
            return Err(io::Error::other("IPC listener exited before startup"));
        }
        Ok(Self {
            stop,
            wait_handle,
            thread: Mutex::new(Some(worker)),
        })
    }

    pub(super) fn stop(&self) -> io::Result<()> {
        self.stop.signal();
        wait_with_sent_messages(&self.wait_handle);
        // The actual OS thread has exited, including thread-local cleanup. Joining
        // under the short mutex cannot block a native callback or UI pump.
        if let Some(thread) = self.thread.lock().unwrap_or_else(|e| e.into_inner()).take() {
            thread
                .join()
                .map_err(|_| io::Error::other("IPC listener panicked"))?;
        }
        Ok(())
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}
