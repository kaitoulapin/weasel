//! Single-instance election and one-byte, session-local page activation IPC.
use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::null,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use async_channel::{Receiver, Sender};
use windows_sys::Win32::{
    Foundation::{
        ERROR_ACCESS_DENIED, ERROR_BROKEN_PIPE, ERROR_FILE_NOT_FOUND, ERROR_IO_PENDING,
        ERROR_MORE_DATA, ERROR_NO_DATA, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, GENERIC_READ,
        GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT,
    },
    Storage::FileSystem::{
        CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, OPEN_EXISTING,
        PIPE_ACCESS_DUPLEX, ReadFile, WriteFile,
    },
    System::{
        IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
        Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeClientSessionId,
            GetNamedPipeServerProcessId, PIPE_READMODE_MESSAGE, PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_TYPE_MESSAGE, PIPE_WAIT,
        },
        RemoteDesktop::ProcessIdToSessionId,
        Threading::{
            CreateEventW, GetCurrentProcessId, INFINITE, ResetEvent, SetEvent,
            WaitForMultipleObjects, WaitForSingleObject,
        },
    },
    UI::WindowsAndMessaging::AllowSetForegroundWindow,
};

use crate::view::Page;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Request {
    Activate,
    Page(Page),
}

impl Request {
    pub(crate) fn encode(self) -> u8 {
        match self {
            Self::Activate => 0,
            Self::Page(Page::Maintenance) => 1,
            Self::Page(Page::Schemes) => 2,
            Self::Page(Page::Themes) => 3,
            Self::Page(Page::Dictionaries) => 4,
        }
    }

    fn decode(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Activate),
            1 => Some(Self::Page(Page::Maintenance)),
            2 => Some(Self::Page(Page::Schemes)),
            3 => Some(Self::Page(Page::Themes)),
            4 => Some(Self::Page(Page::Dictionaries)),
            _ => None,
        }
    }
}

pub(crate) enum Start {
    Primary(Primary, Receiver<Request>),
    Forwarded,
}

/// The listener's pipe remains alive until this guard is dropped, including
/// if the worker has already returned an error.
pub(crate) struct Primary {
    stop: OwnedHandle,
    worker: Option<JoinHandle<OwnedHandle>>,
}

impl Drop for Primary {
    fn drop(&mut self) {
        // SAFETY: the event remains owned until the worker exits.
        unsafe { SetEvent(self.stop.as_raw_handle()) };
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn session_id() -> io::Result<u32> {
    let mut id = 0;
    // SAFETY: Provide valid writable storage and the current process ID.
    if unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut id) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(id)
}

pub(crate) fn start(request: Request) -> io::Result<Start> {
    let session = session_id()?;
    let path = format!(r"\\.\pipe\Weasel.ConfigUI.v1.{session}");
    start_at(&path, session, request)
}

fn start_at(path: &str, session: u32, request: Request) -> io::Result<Start> {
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
            let stop = event()?;
            let worker_stop = stop.try_clone()?;
            let (sender, receiver) = async_channel::unbounded();
            let worker = thread::Builder::new()
                .name("weasel-config-launch".into())
                .spawn(move || {
                    if let Err(error) = serve(&pipe, &worker_stop, session, sender) {
                        eprintln!("weasel-config-ui: activation listener: {error}");
                    }
                    pipe
                })?;
            return Ok(Start::Primary(
                Primary {
                    stop,
                    worker: Some(worker),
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

fn forward(path: &str, request: Request) -> io::Result<()> {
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
    let stop = event()?;
    let completion = event()?;
    let (pipe, stop, completion) = (
        client.as_raw_handle(),
        stop.as_raw_handle(),
        completion.as_raw_handle(),
    );
    if !write_byte(pipe, stop, completion, request.encode())?
        || read_byte(pipe, stop, completion)? != Some(ACK)
    {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "existing Settings window did not acknowledge the request",
        ));
    }
    Ok(())
}
fn event() -> io::Result<OwnedHandle> {
    // SAFETY: unnamed, manual-reset event with default security attributes.
    let raw = unsafe { CreateEventW(null(), 1, 0, null()) };
    if raw.is_null() {
        Err(io::Error::last_os_error())
    } else {
        // SAFETY: we have exclusive ownership of the returned event handle.
        Ok(unsafe { OwnedHandle::from_raw_handle(raw) })
    }
}

/// Complete an outstanding overlapped operation before its buffer goes out of
/// scope. On cancellation we still wait for Windows to acknowledge completion.
fn wait_io(
    pipe: HANDLE,
    stop: HANDLE,
    operation: &OVERLAPPED,
    timeout: u32,
) -> io::Result<Option<u32>> {
    let handles = [stop, operation.hEvent];
    // SAFETY: both handles and the in-flight OVERLAPPED remain valid.
    let wait = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, timeout) };
    let mut transferred = 0;
    if wait == WAIT_OBJECT_0 + 1 {
        // SAFETY: the completion event was signaled; operation is still live.
        if unsafe { GetOverlappedResult(pipe, operation, &mut transferred, 0) } == 0 {
            return Err(io::Error::last_os_error());
        }
        return Ok(Some(transferred));
    }
    let error = if wait != WAIT_OBJECT_0 && wait != WAIT_TIMEOUT {
        Some(io::Error::last_os_error())
    } else {
        None
    };
    // SAFETY: operation and all associated data remain live until the
    // cancellation or already-finished I/O is reaped by GetOverlappedResult.
    unsafe {
        CancelIoEx(pipe, operation);
        GetOverlappedResult(pipe, operation, &mut transferred, 1);
    }
    match error {
        Some(error) => Err(error),
        None => Ok(None),
    }
}

fn connect(pipe: HANDLE, stop: HANDLE, event: HANDLE) -> io::Result<bool> {
    let mut operation = OVERLAPPED {
        hEvent: event,
        ..Default::default()
    };
    // SAFETY: reset the event before beginning this unique operation.
    unsafe { ResetEvent(event) };
    // SAFETY: operation lives through its completion or cancellation.
    if unsafe { ConnectNamedPipe(pipe, &mut operation) } != 0 {
        return Ok(true);
    }
    let error = io::Error::last_os_error();
    match error.raw_os_error() {
        Some(e) if e == ERROR_PIPE_CONNECTED as i32 => Ok(true),
        Some(e) if e == ERROR_IO_PENDING as i32 => {
            Ok(wait_io(pipe, stop, &operation, INFINITE)?.is_some())
        }
        Some(e) if e == ERROR_NO_DATA as i32 => {
            // SAFETY: the previous client disconnected before ConnectNamedPipe.
            unsafe { DisconnectNamedPipe(pipe) };
            Ok(false)
        }
        _ => Err(error),
    }
}

fn read_byte(pipe: HANDLE, stop: HANDLE, event: HANDLE) -> io::Result<Option<u8>> {
    let mut byte = 0;
    let mut n = 0;
    let mut operation = OVERLAPPED {
        hEvent: event,
        ..Default::default()
    };
    // SAFETY: reset the event for this new operation.
    unsafe { ResetEvent(event) };
    // SAFETY: byte and operation are live until the operation completes.
    let status = unsafe { ReadFile(pipe, &mut byte, 1, &mut n, &mut operation) };
    let result = if status != 0 {
        Ok(Some(n))
    } else {
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(ERROR_IO_PENDING as i32) {
            wait_io(pipe, stop, &operation, 2000)
        } else {
            Err(error)
        }
    };
    match result {
        Ok(Some(1)) => Ok(Some(byte)),
        Ok(_) => Ok(None),
        Err(error) if matches!(error.raw_os_error(), Some(e) if e == ERROR_BROKEN_PIPE as i32 || e == ERROR_NO_DATA as i32 || e == ERROR_MORE_DATA as i32) => {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

fn write_byte(pipe: HANDLE, stop: HANDLE, event: HANDLE, byte: u8) -> io::Result<bool> {
    let mut n = 0;
    let mut operation = OVERLAPPED {
        hEvent: event,
        ..Default::default()
    };
    // SAFETY: event is alive and this is a unique overlapped operation.
    unsafe { ResetEvent(event) };
    // SAFETY: byte and operation remain live until completion.
    if unsafe { WriteFile(pipe, &byte, 1, &mut n, &mut operation) } != 0 {
        return Ok(n == 1);
    }
    let error = io::Error::last_os_error();
    if error.raw_os_error() == Some(ERROR_IO_PENDING as i32) {
        Ok(wait_io(pipe, stop, &operation, 2000)? == Some(1))
    } else {
        Err(error)
    }
}

fn serve(
    pipe: &OwnedHandle,
    stop: &OwnedHandle,
    session: u32,
    sender: Sender<Request>,
) -> io::Result<()> {
    let event = event()?;
    let (pipe, stop, event) = (
        pipe.as_raw_handle(),
        stop.as_raw_handle(),
        event.as_raw_handle(),
    );
    // SAFETY: the stop event is owned by the worker for the complete loop.
    while unsafe { WaitForSingleObject(stop, 0) } == WAIT_TIMEOUT {
        if !connect(pipe, stop, event)? {
            continue;
        }
        let mut client_session = 0;
        // SAFETY: the pipe is connected and the output is writable. The
        // client waits for our acknowledgment before closing its handle.
        if unsafe { GetNamedPipeClientSessionId(pipe, &mut client_session) } != 0
            && client_session == session
            && let Ok(Some(byte)) = read_byte(pipe, stop, event)
            && let Some(request) = Request::decode(byte)
            && sender.send_blocking(request).is_ok()
            && write_byte(pipe, stop, event, ACK).unwrap_or(false)
        {
            // A server disconnect can discard an unread reply. Wait for the
            // client to consume ACK and close, bounded by read_byte's timeout.
            let _ = read_byte(pipe, stop, event);
        }
        // SAFETY: all associated operations have completed or been reaped.
        unsafe { DisconnectNamedPipe(pipe) };
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_page_activation_protocol() {
        for request in [
            Request::Activate,
            Request::Page(Page::Maintenance),
            Request::Page(Page::Schemes),
            Request::Page(Page::Themes),
            Request::Page(Page::Dictionaries),
        ] {
            assert_eq!(Request::decode(request.encode()), Some(request));
        }
        for byte in 5..=255 {
            assert_eq!(Request::decode(byte), None);
        }
    }

    #[test]
    fn concurrent_launcher_forwards_to_first_instance_and_releases_endpoint() {
        let id = session_id().unwrap();
        let path = format!(r"\\.\pipe\Weasel.ConfigUI.Test.{}.{id}", std::process::id());
        let Start::Primary(primary, requests) = start_at(&path, id, Request::Activate).unwrap()
        else {
            panic!("test pipe already exists");
        };
        for request in [
            Request::Page(Page::Themes),
            Request::Page(Page::Dictionaries),
            Request::Activate,
        ] {
            assert!(matches!(
                start_at(&path, id, request).unwrap(),
                Start::Forwarded
            ));
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                match requests.try_recv() {
                    Ok(received) => {
                        assert_eq!(received, request);
                        break;
                    }
                    Err(async_channel::TryRecvError::Empty) if Instant::now() < deadline => {
                        thread::sleep(Duration::from_millis(10))
                    }
                    Err(error) => panic!("forward was not received: {error}"),
                }
            }
        }
        drop(primary);
        assert!(matches!(
            start_at(&path, id, Request::Activate).unwrap(),
            Start::Primary(..)
        ));
    }
}
