use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use windows_sys::Win32::Foundation::ERROR_PIPE_CONNECTED;
use windows_sys::Win32::Storage::FileSystem::{FlushFileBuffers, PIPE_ACCESS_DUPLEX};
use windows_sys::Win32::System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, PIPE_TYPE_MESSAGE};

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

fn server(name: &[u16]) -> OwnedHandle {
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
    unsafe { OwnedHandle::from_raw_handle(raw) }
}

fn accept(pipe: &OwnedHandle) {
    // SAFETY: the handle is live and synchronous; no OVERLAPPED is needed.
    let ok = unsafe { ConnectNamedPipe(pipe.as_raw_handle(), null_mut()) };
    if ok == 0 {
        assert_eq!(
            io::Error::last_os_error().raw_os_error(),
            Some(ERROR_PIPE_CONNECTED as i32)
        );
    }
}

fn flush(pipe: &OwnedHandle) {
    // SAFETY: the fixture owns the live pipe. Flush waits for the client to
    // read the last reply before the fixture closes its end of the connection.
    assert_ne!(unsafe { FlushFileBuffers(pipe.as_raw_handle()) }, 0);
}

#[test]
fn absent_server_returns_not_found() {
    assert_eq!(
        MaintenanceClient::connect(&name()).err().unwrap().kind(),
        io::ErrorKind::NotFound
    );
}

#[test]
fn sends_native_frames_and_accepts_zero_ack_on_one_connection() {
    let name = name();
    let fixture = server(&name);
    let worker = thread::spawn(move || {
        accept(&fixture);
        for low_byte in [0x09, 0x0a] {
            let mut frame = [0; 12];
            read(&fixture, &mut frame).unwrap();
            assert_eq!(frame, [low_byte, 0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            write(&fixture, &[0; 4]).unwrap();
        }
        flush(&fixture);
    });
    let mut client = MaintenanceClient::connect(&name).unwrap();
    client.send(START).unwrap();
    client.send(END).unwrap();
    worker.join().unwrap();
}

#[test]
fn reconnects_after_server_restart_between_start_and_end() {
    let name = name();
    let first = server(&name);
    let worker = thread::spawn(move || {
        accept(&first);
        read(&first, &mut [0; 12]).unwrap();
        write(&first, &[0; 4]).unwrap();
        flush(&first);
    });
    let mut client = MaintenanceClient::connect(&name).unwrap();
    client.send(START).unwrap();
    worker.join().unwrap();

    let second = server(&name);
    let worker = thread::spawn(move || {
        accept(&second);
        let mut frame = [0; 12];
        read(&second, &mut frame).unwrap();
        assert_eq!(frame, [0x0a, 0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        write(&second, &[0; 4]).unwrap();
        flush(&second);
    });
    client.send(END).unwrap();
    worker.join().unwrap();
}

#[test]
fn drops_the_connection_on_a_short_reply() {
    let name = name();
    let fixture = server(&name);
    let worker = thread::spawn(move || {
        accept(&fixture);
        read(&fixture, &mut [0; 12]).unwrap();
        write(&fixture, &[0; 2]).unwrap();
        flush(&fixture);
    });
    let mut client = MaintenanceClient::connect(&name).unwrap();
    assert_eq!(
        client.send(START).unwrap_err().kind(),
        io::ErrorKind::UnexpectedEof
    );
    assert!(client.pipe.is_none());
    worker.join().unwrap();
}

#[test]
fn workspace_guard_releases_mutex_before_resuming_server() {
    use crate::deployer::maintenance::Maintenance;
    use crate::deployer::process::Exclusive;

    let name = name();
    let lock = name.iter().skip(9).copied().chain([0]).collect::<Vec<_>>();
    let fixture = server(&name);
    let worker_lock = lock.clone();
    let worker = thread::spawn(move || {
        accept(&fixture);
        let mut frame = [0; 12];
        read(&fixture, &mut frame).unwrap();
        assert_eq!(u32::from_le_bytes(frame[..4].try_into().unwrap()), START);
        // SAFETY: this fixture owns the NUL-terminated mutex name.
        assert!(
            unsafe { Exclusive::acquire_raw(worker_lock.as_ptr()) }
                .unwrap()
                .is_none()
        );
        write(&fixture, &[0; 4]).unwrap();

        read(&fixture, &mut frame).unwrap();
        assert_eq!(u32::from_le_bytes(frame[..4].try_into().unwrap()), END);
        // SAFETY: same fixture name, now released by Maintenance::drop.
        assert!(
            unsafe { Exclusive::acquire_raw(worker_lock.as_ptr()) }
                .unwrap()
                .is_some()
        );
        write(&fixture, &[0; 4]).unwrap();
        flush(&fixture);
    });
    // SAFETY: lock is NUL-terminated storage that is live throughout the call.
    let mut guard = unsafe { Maintenance::acquire_with_mutex(name, lock.as_ptr()) }
        .unwrap()
        .unwrap();
    guard.enter(true).unwrap();
    drop(guard);
    worker.join().unwrap();
}

#[cfg(feature = "deploy-cli")]
#[test]
fn manual_enter_leaves_service_paused_until_explicit_leave() {
    use crate::deployer::maintenance::Maintenance;
    let name = name();
    let lock = name.iter().skip(9).copied().chain([0]).collect::<Vec<_>>();
    for (command, enter) in [(START, true), (END, false)] {
        let fixture = server(&name);
        let worker = thread::spawn(move || {
            accept(&fixture);
            let mut frame = [0; 12];
            read(&fixture, &mut frame).unwrap();
            assert_eq!(u32::from_le_bytes(frame[..4].try_into().unwrap()), command);
            write(&fixture, &[0; 4]).unwrap();
            flush(&fixture);
            // The manual command must not automatically send another packet.
            assert!(read(&fixture, &mut frame).is_err());
        });
        // SAFETY: lock is NUL-terminated storage that is live throughout the call.
        let guard = unsafe { Maintenance::acquire_with_mutex(name.clone(), lock.as_ptr()) }
            .unwrap()
            .unwrap();
        if enter {
            guard.enter_manual().unwrap();
        } else {
            guard.leave_manual().unwrap();
        }
        worker.join().unwrap();
    }
}
