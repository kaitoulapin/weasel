use std::io;
use std::os::windows::io::{AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use std::ptr::null;
use std::sync::atomic::{AtomicBool, Ordering};

use windows_sys::Win32::Foundation::{
    ERROR_IO_PENDING, ERROR_OPERATION_ABORTED, WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Threading::{
    CreateEventW, INFINITE, ResetEvent, SetEvent, WaitForMultipleObjects, WaitForSingleObject,
};
use windows_sys::core::BOOL;

pub(super) fn event() -> io::Result<OwnedHandle> {
    // SAFETY: create an unnamed manual-reset event, no borrowed attributes.
    let raw = unsafe { CreateEventW(null(), 1, 0, null()) };
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: successful CreateEventW returns a newly owned handle.
    Ok(unsafe { OwnedHandle::from_raw_handle(raw) })
}

/// Pair a cheap atomic check for the input hot path with a Win32 event that
/// wakes a blocked accept/read/write. The owner retains both until all
/// workers and the native stop callback have finished.
pub(crate) struct Cancellation {
    requested: AtomicBool,
    event: OwnedHandle,
}

impl Cancellation {
    pub(crate) fn new() -> io::Result<Self> {
        Ok(Self {
            requested: AtomicBool::new(false),
            event: event()?,
        })
    }

    pub(super) fn requested(&self) -> bool {
        self.requested.load(Ordering::Acquire)
    }

    pub(super) fn wait(&self, millis: u32) -> io::Result<bool> {
        if self.requested() {
            return Ok(true);
        }
        // SAFETY: the owned event stays live through the call.
        match unsafe { WaitForSingleObject(self.event.as_raw_handle(), millis) } {
            WAIT_OBJECT_0 => Ok(true),
            WAIT_TIMEOUT => Ok(false),
            WAIT_FAILED => Err(io::Error::last_os_error()),
            _ => Err(io::Error::other("unexpected stop event wait result")),
        }
    }

    pub(crate) fn signal(&self) {
        self.requested.store(true, Ordering::Release);
        // SAFETY: the event remains live until every worker is joined.
        unsafe { SetEvent(self.event.as_raw_handle()) };
    }
}

/// Ensures the stop event is signaled before scoped thread cleanup on errors
/// or panics, not just on the normal exit path.
pub(super) struct SignalOnDrop<'a>(pub(super) &'a Cancellation);

impl Drop for SignalOnDrop<'_> {
    fn drop(&mut self) {
        self.0.signal();
    }
}

pub(super) struct OverlappedIo {
    event: OwnedHandle,
}

impl OverlappedIo {
    pub(super) fn new() -> io::Result<Self> {
        Ok(Self { event: event()? })
    }

    /// # Safety
    /// The issue callback must initiate exactly one native overlapped
    /// operation on file, and any buffer it uses must remain live and
    /// exclusive until this method returns. It must not panic after issuing.
    pub(super) unsafe fn run(
        &mut self,
        file: BorrowedHandle<'_>,
        stop: &Cancellation,
        issue: impl FnOnce(*mut OVERLAPPED) -> BOOL,
    ) -> io::Result<u32> {
        let file = file.as_raw_handle();
        // SAFETY: this event belongs exclusively to this operation.
        if unsafe { ResetEvent(self.event.as_raw_handle()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut operation = OVERLAPPED {
            hEvent: self.event.as_raw_handle(),
            ..Default::default()
        };
        // OVERLAPPED lives on this stack through completion or drained cancellation.
        let success = issue(&mut operation);
        if success == 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(ERROR_IO_PENDING as i32) {
                return Err(error);
            }
            let events = [stop.event.as_raw_handle(), self.event.as_raw_handle()];
            // SAFETY: both events and operation remain live; only this
            // worker uses its operation event.
            let result = unsafe { WaitForMultipleObjects(2, events.as_ptr(), 0, INFINITE) };
            if result != WAIT_OBJECT_0 + 1 {
                let error = if result == WAIT_OBJECT_0 {
                    io::Error::from_raw_os_error(ERROR_OPERATION_ABORTED as i32)
                } else if result == WAIT_FAILED {
                    io::Error::last_os_error()
                } else {
                    io::Error::other("unexpected overlapped wait result")
                };
                let mut transferred = 0;
                // SAFETY: CancelIoEx only requests cancellation. Drain the
                // specific operation before letting its stack/buffer go,
                // even when it completed concurrently with cancellation.
                unsafe {
                    CancelIoEx(file, &operation);
                    GetOverlappedResult(file, &operation, &mut transferred, 1);
                }
                return Err(error);
            }
        }

        let mut transferred = 0;
        // SAFETY: operation completed synchronously or signaled its event.
        if unsafe { GetOverlappedResult(file, &operation, &mut transferred, 0) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(transferred)
    }
}

pub(super) fn aborted() -> io::Error {
    io::Error::from_raw_os_error(ERROR_OPERATION_ABORTED as i32)
}
