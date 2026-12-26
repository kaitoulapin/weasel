#![forbid(unsafe_code)]
//! A thread-affine Rust owner. Rime's EngineRuntime includes a MutexGuard
//! and must be created, used and destroyed on one thread. Only owned messages
//! cross the boundary; neither an engine reference nor an HWND crosses it.
use std::{
    io,
    sync::mpsc,
    thread::{self, JoinHandle},
};

type Operation<S> = Box<dyn FnOnce(&mut S) + Send + 'static>;
enum Message<S> {
    Run(Operation<S>),
    Stop,
}

pub(crate) struct ActorHandle<S> {
    sender: mpsc::SyncSender<Message<S>>,
}
impl<S> Clone for ActorHandle<S> {
    fn clone(&self) -> Self {
        Self {
            sender: self.sender.clone(),
        }
    }
}

impl<S: 'static> ActorHandle<S> {
    /// Synchronous request from IPC workers; never call from the window
    /// message procedure. The reply owns all returned values.
    pub(crate) fn call<T: Send + 'static>(
        &self,
        op: impl FnOnce(&mut S) -> T + Send + 'static,
    ) -> io::Result<T> {
        let (tx, rx) = mpsc::sync_channel(1);
        self.sender
            .send(Message::Run(Box::new(move |state| {
                let _ = tx.send(op(state));
            })))
            .map_err(|_| io::Error::from(io::ErrorKind::BrokenPipe))?;
        rx.recv().map_err(|_| io::ErrorKind::BrokenPipe.into())
    }

    /// The UI thread can post a value-only action without waiting for input
    /// processing. A full queue can be retried by the existing window gate.
    pub(crate) fn try_post(&self, op: impl FnOnce(&mut S) + Send + 'static) -> io::Result<()> {
        self.sender
            .try_send(Message::Run(Box::new(op)))
            .map_err(|error| match error {
                mpsc::TrySendError::Full(_) => io::ErrorKind::WouldBlock.into(),
                mpsc::TrySendError::Disconnected(_) => io::ErrorKind::BrokenPipe.into(),
            })
    }
}

/// Owns the worker. Drop requests orderly shutdown and joins, so a host
/// cannot release the runtime guard on the UI or IPC thread.
pub(crate) struct Actor<S> {
    handle: ActorHandle<S>,
    worker: Option<JoinHandle<()>>,
}
impl<S: 'static> Actor<S> {
    pub(crate) fn spawn(
        name: &str,
        init: impl FnOnce() -> io::Result<S> + Send + 'static,
    ) -> io::Result<Self> {
        let (sender, receiver) = mpsc::sync_channel(32);
        let (ready, started) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name(name.to_owned())
            .spawn(move || {
                let mut state = match init() {
                    Ok(state) => state,
                    Err(error) => {
                        let _ = ready.send(Err(error));
                        return;
                    }
                };
                if ready.send(Ok(())).is_err() {
                    return;
                }
                while let Ok(message) = receiver.recv() {
                    match message {
                        Message::Run(op) => op(&mut state),
                        Message::Stop => break,
                    }
                }
            })?;
        match started.recv() {
            Ok(Ok(())) => Ok(Self {
                handle: ActorHandle { sender },
                worker: Some(worker),
            }),
            result => {
                let _ = worker.join();
                Err(result
                    .unwrap_or_else(|_| Err(io::Error::other("runtime thread exited")))
                    .unwrap_err())
            }
        }
    }
    pub(crate) fn handle(&self) -> ActorHandle<S> {
        self.handle.clone()
    }
}
impl<S> Drop for Actor<S> {
    fn drop(&mut self) {
        let _ = self.handle.sender.send(Message::Stop);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, rc::Rc};
    #[test]
    fn non_send_owner_stays_on_one_thread_and_drops_there() {
        struct State {
            value: Rc<Cell<u32>>,
            owner: thread::ThreadId,
            dropped: mpsc::Sender<thread::ThreadId>,
        }
        impl Drop for State {
            fn drop(&mut self) {
                assert_eq!(thread::current().id(), self.owner);
                let _ = self.dropped.send(thread::current().id());
            }
        }
        let (tx, rx) = mpsc::channel();
        let actor = Actor::spawn("test-owner", || {
            Ok(State {
                owner: thread::current().id(),
                value: Rc::new(Cell::new(0)),
                dropped: tx,
            })
        })
        .unwrap();
        let handle = actor.handle();
        handle.try_post(|state| state.value.set(7)).unwrap();
        let (owner, value) = handle
            .call(|state| {
                assert_eq!(thread::current().id(), state.owner);
                (state.owner, state.value.get())
            })
            .unwrap();
        assert_eq!(value, 7);
        assert_ne!(owner, thread::current().id());
        drop(actor);
        assert_eq!(rx.recv().unwrap(), owner);
        assert!(handle.call(|_| ()).is_err());
    }
}
