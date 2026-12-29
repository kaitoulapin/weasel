//! Own the dispatch gate and worker lifetime independently of the native host.

#[cfg(any(test, feature = "desktop-host"))]
pub(crate) mod actor;
mod listener;

use std::{
    io,
    sync::{Arc, Mutex},
};

use weasel_ipc::server::Cancellation;
use windows_sys::Win32::Foundation::ERROR_ALREADY_EXISTS;

use crate::dispatch::Dispatcher;
use listener::Listener;

#[derive(Default)]
pub(crate) struct Runtime {
    dispatcher: Arc<Dispatcher>,
    listener: Mutex<Option<Arc<Listener>>>,
    #[cfg(feature = "native-engine")]
    pub(crate) engine: Option<Box<std::cell::UnsafeCell<weasel_engine::EngineState>>>,
}

impl Runtime {
    pub(crate) fn dispatcher(&self) -> &Dispatcher {
        &self.dispatcher
    }

    pub(crate) fn start(
        &self,
        run: impl FnOnce(&Dispatcher, &Cancellation) + Send + 'static,
    ) -> io::Result<()> {
        let mut active = self.listener.lock().unwrap_or_else(|e| e.into_inner());
        if active.is_some() {
            return Err(io::Error::from_raw_os_error(ERROR_ALREADY_EXISTS as i32));
        }
        let dispatcher = Arc::clone(&self.dispatcher);
        *active = Some(Arc::new(Listener::spawn(move |stop| {
            run(&dispatcher, stop)
        })?));
        Ok(())
    }

    pub(crate) fn stop(&self) -> io::Result<()> {
        // Do not hold the state mutex while pumping sent messages: a window
        // callback can re-enter the runtime. Keep an independent strong
        // reference until the wait and join have both finished.
        let listener = self
            .listener
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let Some(listener) = listener else {
            return Ok(());
        };
        let result = listener.stop();
        let mut active = self.listener.lock().unwrap_or_else(|e| e.into_inner());
        if active
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, &listener))
        {
            active.take();
        }
        result
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

#[cfg(test)]
mod tests;

#[cfg(all(test, feature = "desktop-host"))]
#[allow(
    unsafe_code,
    reason = "test-only Windows thread priority and process affinity"
)]
mod actor_priority_bench;
