//! Single-instance election and one-byte, session-local page activation IPC.
use std::{
    io,
    os::windows::io::{AsHandle, AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle},
    ptr::null,
    sync::Arc,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use async_channel::{Receiver, Sender};
use windows_sys::Win32::{
    Foundation::{
        ERROR_ACCESS_DENIED, ERROR_BROKEN_PIPE, ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA,
        ERROR_NO_DATA, ERROR_OPERATION_ABORTED, ERROR_PIPE_BUSY, GENERIC_READ, GENERIC_WRITE,
        INVALID_HANDLE_VALUE,
    },
    Storage::FileSystem::{
        CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, OPEN_EXISTING,
        PIPE_ACCESS_DUPLEX,
    },
    System::{
        Pipes::{
            CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeClientSessionId,
            GetNamedPipeServerProcessId, PIPE_READMODE_MESSAGE, PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_TYPE_MESSAGE, PIPE_WAIT,
        },
        RemoteDesktop::ProcessIdToSessionId,
        Threading::GetCurrentProcessId,
    },
    UI::WindowsAndMessaging::AllowSetForegroundWindow,
};

use crate::overlapped::{Cancellation, OverlappedIo};

pub enum Start<T> {
    Primary(Primary, Receiver<T>),
    Forwarded,
}

/// The listener's pipe remains alive until this guard is dropped, including
/// if the worker has already returned an error.
pub struct Primary {
    stop: Arc<Cancellation>,
    worker: Option<JoinHandle<()>>,
    // Keep election ownership independently of worker panics/errors.
    _pipe: OwnedHandle,
}

impl Drop for Primary {
    fn drop(&mut self) {
        self.stop.signal();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub fn session_id() -> io::Result<u32> {
    let mut id = 0;
    // SAFETY: Provide valid writable storage and the current process ID.
    if unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut id) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(id)
}

/// Elect a primary instance or forward a single-byte request. The protocol
/// decoder is supplied by the application and only decoded values are delivered.
pub fn start_at<T: Send + 'static>(
    path: &str,
    session: u32,
    request: u8,
    decode: fn(u8) -> Option<T>,
) -> io::Result<Start<T>> {
    if !path.starts_with(r"\\.\pipe\") || path.contains('\0') {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let deadline = Instant::now() + Duration::from_secs(3);
    let name: Vec<u16> = path.encode_utf16().chain([0]).collect();
    loop {
        // SAFETY: name is NUL-terminated. The default security descriptor is
        // used, remote clients are rejected, and the first instance flag
        // provides atomic ownership even if many launches race.
        let pipe = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED,
                PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                16,
                16,
                0,
                null(),
            )
        };
        if pipe != INVALID_HANDLE_VALUE {
            // SAFETY: this is the newly created unique handle.
            let pipe = unsafe { OwnedHandle::from_raw_handle(pipe) };
            let stop = Arc::new(Cancellation::new()?);
            let worker_stop = Arc::clone(&stop);
            let worker_pipe = pipe.try_clone()?;
            let (sender, receiver) = async_channel::unbounded();
            let worker = thread::Builder::new()
                .name("weasel-config-launch".into())
                .spawn(move || {
                    if let Err(error) = serve(&worker_pipe, &worker_stop, session, sender, decode) {
                        eprintln!("weasel-config-ui: activation listener: {error}");
                    }
                })?;
            return Ok(Start::Primary(
                Primary {
                    stop,
                    worker: Some(worker),
                    _pipe: pipe,
                },
                receiver,
            ));
        }
        let create_error = io::Error::last_os_error();
        if !matches!(create_error.raw_os_error(), Some(e) if e == ERROR_ACCESS_DENIED as i32 || e == ERROR_PIPE_BUSY as i32)
        {
            return Err(create_error);
        }
        match forward(path, request) {
            Ok(()) => return Ok(Start::Forwarded),
            Err(error)
                if Instant::now() < deadline
                    && matches!(error.raw_os_error(), Some(e) if e == ERROR_FILE_NOT_FOUND as i32 || e == ERROR_PIPE_BUSY as i32 || e == ERROR_NO_DATA as i32 || e == ERROR_BROKEN_PIPE as i32) =>
            {
                // The primary may still be starting, handling a different
                // request, or exiting. Retry the atomic election.
                thread::sleep(Duration::from_millis(25));
            }
            Err(error) => return Err(error),
        }
    }
}

const ACK: u8 = 0xa5;

fn forward(path: &str, request: u8) -> io::Result<()> {
    let name: Vec<u16> = path.encode_utf16().chain([0]).collect();
    // SAFETY: name is NUL terminated; the new file handle is overlapped and
    // used only for a bounded request and acknowledgment.
    let client = unsafe {
        CreateFileW(
            name.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            0,
            null(),
            OPEN_EXISTING,
            FILE_FLAG_OVERLAPPED,
            std::ptr::null_mut(),
        )
    };
    if client == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: unique handle from CreateFileW.
    let client = unsafe { OwnedHandle::from_raw_handle(client) };
    let mut pid = 0;
    // SAFETY: client is a local live pipe; pid points to writable storage.
    if unsafe { GetNamedPipeServerProcessId(client.as_raw_handle(), &mut pid) } != 0 {
        // SAFETY: the process ID comes from the named pipe. Windows still
        // enforces its foreground rules; a failure does not prevent navigation.
        unsafe { AllowSetForegroundWindow(pid) };
    }
    let stop = Cancellation::new()?;
    let mut io = OverlappedIo::new()?;
    let pipe = client.as_handle();
    if !write_byte(&mut io, pipe, &stop, request)? || read_byte(&mut io, pipe, &stop)? != Some(ACK)
    {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "existing Settings window did not acknowledge the request",
        ));
    }
    Ok(())
}
const REQUEST_TIMEOUT_MS: u32 = 2000;

fn cancelled_or_timed_out(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::TimedOut
        || error.raw_os_error() == Some(ERROR_OPERATION_ABORTED as i32)
}

fn read_byte(
    io: &mut OverlappedIo,
    pipe: BorrowedHandle<'_>,
    stop: &Cancellation,
) -> io::Result<Option<u8>> {
    let mut byte = [0];
    match io.read(pipe, stop, &mut byte, REQUEST_TIMEOUT_MS) {
        Ok(1) => Ok(Some(byte[0])),
        Ok(_) => Ok(None),
        Err(error)
            if cancelled_or_timed_out(&error)
                || matches!(error.raw_os_error(), Some(e) if e == ERROR_BROKEN_PIPE as i32 || e == ERROR_NO_DATA as i32 || e == ERROR_MORE_DATA as i32) =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

fn write_byte(
    io: &mut OverlappedIo,
    pipe: BorrowedHandle<'_>,
    stop: &Cancellation,
    byte: u8,
) -> io::Result<bool> {
    match io.write(pipe, stop, &[byte], REQUEST_TIMEOUT_MS) {
        Ok(count) => Ok(count == 1),
        Err(error) if cancelled_or_timed_out(&error) => Ok(false),
        Err(error) => Err(error),
    }
}

fn serve<T: Send + 'static>(
    pipe: &OwnedHandle,
    stop: &Cancellation,
    session: u32,
    sender: Sender<T>,
    decode: fn(u8) -> Option<T>,
) -> io::Result<()> {
    let mut io = OverlappedIo::new()?;
    let pipe = pipe.as_handle();
    while !stop.requested() {
        match io.connect(pipe, stop) {
            Ok(()) => {}
            Err(error) if cancelled_or_timed_out(&error) => break,
            Err(error) if error.raw_os_error() == Some(ERROR_NO_DATA as i32) => {
                // SAFETY: the previous connection closed before accepting.
                unsafe { DisconnectNamedPipe(pipe.as_raw_handle()) };
                continue;
            }
            Err(error) => return Err(error),
        }
        let mut client_session = 0;
        // SAFETY: the pipe is connected and the output is writable. The
        // client waits for our acknowledgment before closing its handle.
        if unsafe { GetNamedPipeClientSessionId(pipe.as_raw_handle(), &mut client_session) } != 0
            && client_session == session
            && let Ok(Some(byte)) = read_byte(&mut io, pipe, stop)
            && let Some(request) = decode(byte)
            && sender.send_blocking(request).is_ok()
            && write_byte(&mut io, pipe, stop, ACK).unwrap_or(false)
        {
            // A server disconnect can discard an unread reply. Wait for the
            // client to consume ACK and close, bounded by read_byte's timeout.
            let _ = read_byte(&mut io, pipe, stop);
        }
        // SAFETY: all associated operations have completed or been reaped.
        unsafe { DisconnectNamedPipe(pipe.as_raw_handle()) };
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primary_retains_election_after_worker_panics() {
        fn panic_decoder(_: u8) -> Option<u8> {
            panic!("fixture decoder panic")
        }
        let session = session_id().unwrap();
        let path = format!(
            r"\\.\pipe\Weasel.Activation.Panic.{}.{session}",
            std::process::id()
        );
        let Start::Primary(primary, _receiver) =
            start_at(&path, session, 0, panic_decoder).unwrap()
        else {
            panic!("fixture endpoint already exists");
        };
        // The decoder unwinds before it writes an ACK. The caller times out.
        assert!(forward(&path, 1).is_err());
        assert!(primary.worker.as_ref().unwrap().is_finished());
        let name: Vec<u16> = path.encode_utf16().chain([0]).collect();
        // SAFETY: unique fixture name; the handle must not be creatable until
        // the primary owner drops, even though its worker has already exited.
        let duplicate = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED,
                PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                16,
                16,
                0,
                null(),
            )
        };
        if duplicate != INVALID_HANDLE_VALUE {
            // SAFETY: close this unexpected owned test handle before failing.
            drop(unsafe { OwnedHandle::from_raw_handle(duplicate) });
            panic!("election escaped the primary owner");
        }
        drop(primary);
        assert!(matches!(
            start_at(&path, session, 0, Some).unwrap(),
            Start::Primary(..)
        ));
    }
}
