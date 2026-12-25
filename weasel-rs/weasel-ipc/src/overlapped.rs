use std::io;
use std::os::windows::io::{AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};

use windows_sys::Win32::Foundation::{
    ERROR_IO_PENDING, ERROR_OPERATION_ABORTED, WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::Storage::FileSystem::{ReadFile, WriteFile};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
#[cfg(feature = "native-server")]
use windows_sys::Win32::System::Threading::WaitForSingleObject;
use windows_sys::Win32::System::Threading::{CreateEventW, ResetEvent, WaitForMultipleObjects};
#[cfg(any(test, feature = "native-server", feature = "ui-activation"))]
use windows_sys::Win32::System::Threading::{INFINITE, SetEvent};
#[cfg(any(test, feature = "native-server", feature = "ui-activation"))]
use windows_sys::Win32::{Foundation::ERROR_PIPE_CONNECTED, System::Pipes::ConnectNamedPipe};
use windows_sys::core::BOOL;

fn event() -> io::Result<OwnedHandle> {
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
pub struct Cancellation {
    requested: AtomicBool,
    event: OwnedHandle,
}

impl Cancellation {
    pub fn new() -> io::Result<Self> {
        Ok(Self {
            requested: AtomicBool::new(false),
            event: event()?,
        })
    }

    pub fn requested(&self) -> bool {
        self.requested.load(Ordering::Acquire)
    }

    #[cfg(feature = "native-server")]
    pub(crate) fn wait(&self, millis: u32) -> io::Result<bool> {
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

    #[cfg(any(test, feature = "native-server", feature = "ui-activation"))]
    pub fn signal(&self) {
        self.requested.store(true, Ordering::Release);
        // SAFETY: the event remains live until every worker is joined.
        unsafe { SetEvent(self.event.as_raw_handle()) };
    }
}

/// Ensures the stop event is signaled before scoped thread cleanup on errors
/// or panics, not just on the normal exit path.
#[cfg(feature = "native-server")]
pub(crate) struct SignalOnDrop<'a>(pub(crate) &'a Cancellation);

#[cfg(feature = "native-server")]
impl Drop for SignalOnDrop<'_> {
    fn drop(&mut self) {
        self.0.signal();
    }
}

/// An issued operation must be reaped before its stack OVERLAPPED or buffer
/// can leave scope. The guard is armed before issuing, including unwind paths.
struct Pending<'a> {
    file: BorrowedHandle<'a>,
    operation: &'a mut OVERLAPPED,
    armed: bool,
}

impl Pending<'_> {
    fn finish(mut self) -> io::Result<usize> {
        let mut transferred = 0;
        // SAFETY: only called on successful issue or after completion event.
        if unsafe {
            GetOverlappedResult(
                self.file.as_raw_handle(),
                self.operation,
                &mut transferred,
                0,
            )
        } == 0
        {
            // Leave armed; even unexpected completion failures are drained.
            return Err(io::Error::last_os_error());
        }
        self.armed = false;
        Ok(transferred as usize)
    }
}

impl Drop for Pending<'_> {
    fn drop(&mut self) {
        if self.armed {
            let mut transferred = 0;
            // SAFETY: CancelIoEx requests cancellation; reaping it synchronously
            // guarantees the OS can no longer reference the stack or buffer.
            // This also covers already-completed operations and unwinding.
            unsafe {
                CancelIoEx(self.file.as_raw_handle(), self.operation);
                GetOverlappedResult(
                    self.file.as_raw_handle(),
                    self.operation,
                    &mut transferred,
                    1,
                );
            }
        }
    }
}

/// A reusable completion event with a typed, synchronous facade over overlapped I/O.
/// Each call keeps the borrowed pipe and data alive until completion or cancellation.
pub(crate) struct OverlappedIo {
    event: OwnedHandle,
}

impl OverlappedIo {
    pub(crate) fn new() -> io::Result<Self> {
        Ok(Self { event: event()? })
    }

    #[cfg(any(test, feature = "native-server", feature = "ui-activation"))]
    pub(crate) fn connect(
        &mut self,
        pipe: BorrowedHandle<'_>,
        stop: &Cancellation,
    ) -> io::Result<()> {
        // SAFETY: pipe was created overlapped and stays borrowed; connect has no data buffer.
        match unsafe {
            self.run(pipe, stop, INFINITE, |operation| {
                ConnectNamedPipe(pipe.as_raw_handle(), operation)
            })
        } {
            Ok(_) => Ok(()),
            Err(error) if error.raw_os_error() == Some(ERROR_PIPE_CONNECTED as i32) => Ok(()),
            Err(error) => Err(error),
        }
    }

    pub(crate) fn read(
        &mut self,
        pipe: BorrowedHandle<'_>,
        stop: &Cancellation,
        buffer: &mut [u8],
        timeout: u32,
    ) -> io::Result<usize> {
        let size = u32::try_from(buffer.len()).map_err(|_| io::ErrorKind::InvalidInput)?;
        // SAFETY: buffer is exclusively borrowed throughout run, including its guard's Drop.
        unsafe {
            self.run(pipe, stop, timeout, |operation| {
                ReadFile(
                    pipe.as_raw_handle(),
                    buffer.as_mut_ptr(),
                    size,
                    null_mut(),
                    operation,
                )
            })
        }
    }

    pub(crate) fn write(
        &mut self,
        pipe: BorrowedHandle<'_>,
        stop: &Cancellation,
        buffer: &[u8],
        timeout: u32,
    ) -> io::Result<usize> {
        let size = u32::try_from(buffer.len()).map_err(|_| io::ErrorKind::InvalidInput)?;
        // SAFETY: buffer remains borrowed and initialized until the guard drains the operation.
        unsafe {
            self.run(pipe, stop, timeout, |operation| {
                WriteFile(
                    pipe.as_raw_handle(),
                    buffer.as_ptr(),
                    size,
                    null_mut(),
                    operation,
                )
            })
        }
    }

    /// # Safety
    /// The callback issues exactly one native operation on this overlapped pipe.
    /// Any buffer must remain valid and exclusively accessible (for reads) until
    /// this function returns or unwinds. Never return borrowed raw storage.
    unsafe fn run(
        &mut self,
        file: BorrowedHandle<'_>,
        stop: &Cancellation,
        timeout: u32,
        issue: impl FnOnce(*mut OVERLAPPED) -> BOOL,
    ) -> io::Result<usize> {
        if stop.requested() {
            return Err(aborted());
        }
        // SAFETY: this event is exclusively owned by the reusable I/O adapter.
        if unsafe { ResetEvent(self.event.as_raw_handle()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut operation = OVERLAPPED {
            hEvent: self.event.as_raw_handle(),
            ..Default::default()
        };
        let mut pending = Pending {
            file,
            operation: &mut operation,
            armed: true,
        };
        if issue(pending.operation) == 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(ERROR_IO_PENDING as i32) {
                // No operation was queued by a failed immediate call.
                pending.armed = false;
                return Err(error);
            }
            let events = [stop.event.as_raw_handle(), self.event.as_raw_handle()];
            // SAFETY: both handles and the guarded operation remain live.
            match unsafe { WaitForMultipleObjects(2, events.as_ptr(), 0, timeout) } {
                result if result == WAIT_OBJECT_0 + 1 => {}
                WAIT_OBJECT_0 => return Err(aborted()),
                WAIT_TIMEOUT => return Err(io::ErrorKind::TimedOut.into()),
                WAIT_FAILED => return Err(io::Error::last_os_error()),
                _ => return Err(io::Error::other("unexpected overlapped wait result")),
            }
            // Any early return drops Pending and drains the native I/O.
        }
        pending.finish()
    }
}

pub(crate) fn aborted() -> io::Error {
    io::Error::from_raw_os_error(ERROR_OPERATION_ABORTED as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::io::AsHandle;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::{thread, time::Duration};
    use windows_sys::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAG_OVERLAPPED, OPEN_EXISTING, PIPE_ACCESS_DUPLEX,
    };
    use windows_sys::Win32::System::Pipes::{
        CreateNamedPipeW, PIPE_READMODE_MESSAGE, PIPE_TYPE_MESSAGE, PIPE_WAIT,
    };

    fn pair() -> (OwnedHandle, OwnedHandle) {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let name: Vec<u16> = format!(
            r"\\.\pipe\WeaselOverlappedTest-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )
        .encode_utf16()
        .chain([0])
        .collect();
        // SAFETY: unique local pipe, valid terminated name and default security.
        let server = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED,
                PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT,
                1,
                256,
                256,
                0,
                null(),
            )
        };
        assert_ne!(
            server,
            INVALID_HANDLE_VALUE,
            "{}",
            io::Error::last_os_error()
        );
        // SAFETY: successful CreateNamedPipeW transfers ownership.
        let server = unsafe { OwnedHandle::from_raw_handle(server) };
        // SAFETY: unique server above accepts one synchronous client.
        let client = unsafe {
            CreateFileW(
                name.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                0,
                null(),
                OPEN_EXISTING,
                0,
                null_mut(),
            )
        };
        assert_ne!(
            client,
            INVALID_HANDLE_VALUE,
            "{}",
            io::Error::last_os_error()
        );
        // SAFETY: the newly opened client handle is owned by the fixture.
        let client = unsafe { OwnedHandle::from_raw_handle(client) };
        OverlappedIo::new()
            .unwrap()
            .connect(server.as_handle(), &Cancellation::new().unwrap())
            .unwrap();
        (server, client)
    }

    fn write_client(client: &OwnedHandle, byte: u8) {
        let mut written = 0;
        // SAFETY: synchronous client and one live initialized byte.
        let result =
            unsafe { WriteFile(client.as_raw_handle(), &byte, 1, &mut written, null_mut()) };
        assert_ne!(result, 0);
        assert_eq!(written, 1);
    }

    fn read_again(io: &mut OverlappedIo, pipe: &OwnedHandle, client: &OwnedHandle) {
        write_client(client, 0x5a);
        let mut buffer = [0];
        assert_eq!(
            io.read(
                pipe.as_handle(),
                &Cancellation::new().unwrap(),
                &mut buffer,
                1000
            )
            .unwrap(),
            1
        );
        assert_eq!(buffer, [0x5a]);
    }

    #[test]
    fn timed_out_and_cancelled_operations_are_reaped_before_reuse() {
        let (pipe, client) = pair();
        let mut io = OverlappedIo::new().unwrap();
        let mut buffer = [0];
        let stop = Cancellation::new().unwrap();
        assert_eq!(
            io.read(pipe.as_handle(), &stop, &mut buffer, 10)
                .unwrap_err()
                .kind(),
            io::ErrorKind::TimedOut
        );
        read_again(&mut io, &pipe, &client);
        thread::scope(|scope| {
            scope.spawn(|| {
                thread::sleep(Duration::from_millis(20));
                stop.signal();
            });
            assert_eq!(
                io.read(pipe.as_handle(), &stop, &mut buffer, 1000)
                    .unwrap_err()
                    .raw_os_error(),
                Some(ERROR_OPERATION_ABORTED as i32)
            );
        });
        read_again(&mut io, &pipe, &client);
    }

    #[test]
    fn unwind_after_native_issue_drains_before_reusing_buffer_and_event() {
        let (pipe, client) = pair();
        let mut io = OverlappedIo::new().unwrap();
        let stop = Cancellation::new().unwrap();
        let mut buffer = [0u8];
        let mut issued = false;
        let result = catch_unwind(AssertUnwindSafe(|| {
            // SAFETY: the same borrowed buffer stays live across the unwind.
            let _ = unsafe {
                io.run(pipe.as_handle(), &stop, INFINITE, |operation| {
                    assert_eq!(
                        ReadFile(
                            pipe.as_raw_handle(),
                            buffer.as_mut_ptr(),
                            1,
                            null_mut(),
                            operation
                        ),
                        0
                    );
                    assert_eq!(
                        io::Error::last_os_error().raw_os_error(),
                        Some(ERROR_IO_PENDING as i32)
                    );
                    issued = true;
                    panic!("fixture unwind after issuing overlapped read")
                })
            };
        }));
        assert!(issued && result.is_err());
        read_again(&mut io, &pipe, &client);
    }
}
