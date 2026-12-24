use super::*;
use std::fs::File;
use std::io::{Read, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use windows_sys::Win32::Foundation::ERROR_PIPE_CONNECTED;
use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::Storage::FileSystem::{FlushFileBuffers, PIPE_ACCESS_DUPLEX};
use windows_sys::Win32::System::Pipes::PIPE_READMODE_MESSAGE;
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_TYPE_MESSAGE,
};

const START: u32 = 0x8009;
const END: u32 = 0x800a;

fn name() -> Vec<u16> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!(
        r"\\.\pipe\WeaselDeployerIpcTest-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
    .encode_utf16()
    .collect()
}

fn server(name: &[u16]) -> File {
    let name = name.iter().copied().chain([0]).collect::<Vec<_>>();
    // SAFETY: the name is NUL-terminated, and the fixture uses synchronous
    // message mode and default security in a uniquely named local pipe.
    let raw = unsafe {
        CreateNamedPipeW(
            name.as_ptr(),
            PIPE_ACCESS_DUPLEX,
            PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE,
            1,
            4096,
            4096,
            0,
            null(),
        )
    };
    assert_ne!(raw, INVALID_HANDLE_VALUE, "{}", io::Error::last_os_error());
    // SAFETY: CreateNamedPipeW succeeded and transfers ownership to the fixture.
    File::from(unsafe { OwnedHandle::from_raw_handle(raw) })
}

fn accept(pipe: &File) {
    // SAFETY: the handle is live and synchronous; no OVERLAPPED is needed.
    let ok = unsafe { ConnectNamedPipe(pipe.as_raw_handle(), null_mut()) };
    if ok == 0 {
        assert_eq!(
            io::Error::last_os_error().raw_os_error(),
            Some(ERROR_PIPE_CONNECTED as i32)
        );
    }
}

fn flush(pipe: &File) {
    // SAFETY: the fixture owns the live pipe. Flush waits for the client to
    // read the last reply before the fixture closes its end of the connection.
    assert_ne!(unsafe { FlushFileBuffers(pipe.as_raw_handle()) }, 0);
}

#[test]
fn workspace_guard_releases_mutex_before_resuming_server() {
    let name = name();
    let lock = name.iter().skip(9).copied().collect::<Vec<_>>();
    let mut fixture = server(&name);
    let worker_lock = lock.clone();
    let worker = thread::spawn(move || {
        accept(&fixture);
        let mut frame = [0; 12];
        fixture.read_exact(&mut frame).unwrap();
        assert_eq!(u32::from_le_bytes(frame[..4].try_into().unwrap()), START);
        assert!(Exclusive::acquire_named(&worker_lock).unwrap().is_none());
        fixture.write_all(&[0; 4]).unwrap();

        fixture.read_exact(&mut frame).unwrap();
        assert_eq!(u32::from_le_bytes(frame[..4].try_into().unwrap()), END);
        assert!(Exclusive::acquire_named(&worker_lock).unwrap().is_some());
        fixture.write_all(&[0; 4]).unwrap();
        flush(&fixture);
    });
    let mut guard = Maintenance::acquire_with_mutex(name, &lock)
        .unwrap()
        .unwrap();
    guard.enter(true).unwrap();
    drop(guard);
    worker.join().unwrap();
}

#[test]
fn lost_enter_reply_still_resumes_and_releases_the_lock() {
    let name = name();
    let lock = name.iter().skip(9).copied().collect::<Vec<_>>();
    let mut fixture = server(&name);
    let worker_lock = lock.clone();
    let worker = thread::spawn(move || {
        accept(&fixture);
        let mut frame = [0; 12];
        fixture.read_exact(&mut frame).unwrap();
        assert_eq!(u32::from_le_bytes(frame[..4].try_into().unwrap()), START);
        assert!(Exclusive::acquire_named(&worker_lock).unwrap().is_none());
        // A malformed acknowledgement has the same ambiguity as a lost one.
        fixture.write_all(&[0]).unwrap();
        flush(&fixture);
        // SAFETY: the fixture owns the live synchronous server endpoint.
        unsafe { DisconnectNamedPipe(fixture.as_raw_handle()) };
        accept(&fixture);
        fixture.read_exact(&mut frame).unwrap();
        assert_eq!(u32::from_le_bytes(frame[..4].try_into().unwrap()), END);
        assert!(Exclusive::acquire_named(&worker_lock).unwrap().is_some());
        fixture.write_all(&[0; 4]).unwrap();
        flush(&fixture);
    });
    let mut guard = Maintenance::acquire_with_mutex(name, &lock)
        .unwrap()
        .unwrap();
    assert_eq!(
        guard.enter(true).unwrap_err().kind(),
        io::ErrorKind::UnexpectedEof
    );
    // A failed enter has already armed recovery. It must not send START twice.
    assert!(guard.enter(true).is_err());
    guard.finish().unwrap();
    worker.join().unwrap();
}
