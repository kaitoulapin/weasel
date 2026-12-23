//! Cancellation, completion, and thread ownership. The Windows UI thread
//! must service synchronous sent messages during shutdown, not posted ones.

use std::{
    io,
    os::windows::io::{AsHandle, AsRawHandle, OwnedHandle},
    ptr::null_mut,
    sync::{Arc, Mutex, mpsc},
    thread::{self, JoinHandle},
};

use weasel_ipc::server::Cancellation;
use windows_sys::Win32::{
    Foundation::WAIT_OBJECT_0,
    System::Threading::{INFINITE, WaitForSingleObject},
    UI::WindowsAndMessaging::{
        MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_NOREMOVE, PM_QS_SENDMESSAGE,
        PeekMessageW, QS_SENDMESSAGE,
    },
};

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

fn wait_with_sent_messages(thread: &OwnedHandle) {
    let handle = thread.as_raw_handle();
    loop {
        // SAFETY: the independently owned thread handle and its array stay live during wait.
        let result = unsafe {
            MsgWaitForMultipleObjectsEx(1, &handle, INFINITE, QS_SENDMESSAGE, MWMO_INPUTAVAILABLE)
        };
        if result == WAIT_OBJECT_0 {
            return;
        }
        // SAFETY: MSG is writable; this services synchronous sent messages
        // on the caller's thread only, leaving posted commands queued.
        let mut message = MSG::default();
        unsafe {
            PeekMessageW(
                &mut message,
                null_mut(),
                0,
                0,
                PM_NOREMOVE | PM_QS_SENDMESSAGE,
            )
        };
        if result != WAIT_OBJECT_0 + 1 {
            // Unexpected wait failure must not let a native context outlive
            // its owner or force a blocking join while a worker sends a message.
            // SAFETY: bounded wait on the same live thread handle.
            if unsafe { WaitForSingleObject(handle, 10) } == WAIT_OBJECT_0 {
                return;
            }
        }
    }
}
