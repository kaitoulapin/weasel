use super::*;
use crate::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use windows_sys::Win32::Foundation::{
    ERROR_BROKEN_PIPE, ERROR_NO_DATA, ERROR_PIPE_CONNECTED, ERROR_PIPE_NOT_CONNECTED,
};
use windows_sys::Win32::Storage::FileSystem::{FlushFileBuffers, PIPE_ACCESS_DUPLEX};
use windows_sys::Win32::System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, PIPE_TYPE_MESSAGE};

fn name() -> Vec<u16> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!(
        r"\\.\pipe\WeaselHeaderClientTest-{}-{}",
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
        HeaderClient::connect(&name()).err().unwrap().kind(),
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
    let mut client = HeaderClient::connect(&name).unwrap();
    client
        .send(RequestHeader::new(Command::StartMaintenance, 0, 0))
        .unwrap();
    client
        .send(RequestHeader::new(Command::EndMaintenance, 0, 0))
        .unwrap();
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
    let mut client = HeaderClient::connect(&name).unwrap();
    client
        .send(RequestHeader::new(Command::StartMaintenance, 0, 0))
        .unwrap();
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
    client
        .send(RequestHeader::new(Command::EndMaintenance, 0, 0))
        .unwrap();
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
    let mut client = HeaderClient::connect(&name).unwrap();
    assert_eq!(
        client
            .send(RequestHeader::new(Command::StartMaintenance, 0, 0))
            .unwrap_err()
            .kind(),
        io::ErrorKind::UnexpectedEof
    );
    assert!(!client.transport.connected());
    worker.join().unwrap();
}

#[test]
fn sends_nonzero_parameter_and_session_and_decodes_reply() {
    let name = name();
    let fixture = server(&name);
    let worker = thread::spawn(move || {
        accept(&fixture);
        let mut frame = [0; 12];
        read(&fixture, &mut frame).unwrap();
        assert_eq!(
            frame,
            [
                0x0d, 0x80, 0, 0, 0x78, 0x56, 0x34, 0x12, 0xef, 0xcd, 0xab, 0x90
            ]
        );
        write(&fixture, &[0x44, 0x33, 0x22, 0x11]).unwrap();
        flush(&fixture);
    });
    let mut client = HeaderClient::connect(&name).unwrap();
    assert_eq!(
        client
            .send(RequestHeader::new(
                Command::TrayCommand,
                0x12345678,
                0x90abcdef
            ))
            .unwrap(),
        ReplyHeader(0x11223344)
    );
    worker.join().unwrap();
}

#[test]
fn unresponsive_peer_does_not_keep_client_waiting_or_replay_request() {
    let name = name();
    let fixture = server(&name);
    let mut client = HeaderClient::connect_with_timeout(&name, Duration::from_millis(80)).unwrap();
    // Complete the handshake on this thread before the timed transaction.
    // Otherwise a delayed worker can call ConnectNamedPipe after the client
    // times out and closes, receiving ERROR_NO_DATA instead of a connection.
    accept(&fixture);
    let (finished, wait) = std::sync::mpsc::channel();
    let worker = thread::spawn(move || {
        // Keep the connected peer silent until the transaction finishes.
        // The watchdog closes the pipe if a timeout regression hangs send().
        wait.recv_timeout(Duration::from_secs(2)).unwrap();
        // The accepted pipe retains buffered writes after the client closes.
        // Check both the original request and the absence of any replay.
        let mut frame = [0; 12];
        read(&fixture, &mut frame).unwrap();
        assert_eq!(
            frame,
            RequestHeader::new(Command::ShutdownServer, 0, 0).encode()
        );
        let error = read(&fixture, &mut frame).unwrap_err();
        assert!(matches!(
            error.raw_os_error().map(|code| code as u32),
            Some(ERROR_BROKEN_PIPE | ERROR_NO_DATA | ERROR_PIPE_NOT_CONNECTED)
        ));
    });
    let started = Instant::now();
    let result = client.send(RequestHeader::new(Command::ShutdownServer, 0, 0));
    let elapsed = started.elapsed();
    let disconnected = !client.transport.connected();
    drop(client);
    finished.send(()).unwrap();
    worker.join().unwrap();
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::TimedOut);
    assert!(elapsed < Duration::from_millis(400));
    assert!(disconnected);
}

#[test]
fn busy_pipe_connect_has_a_deadline() {
    let name = name();
    let fixture = server(&name);
    let first = HeaderClient::connect_with_timeout(&name, Duration::from_millis(80)).unwrap();
    let started = Instant::now();
    assert_eq!(
        HeaderClient::connect_with_timeout(&name, Duration::from_millis(80))
            .err()
            .unwrap()
            .kind(),
        io::ErrorKind::TimedOut
    );
    assert!(started.elapsed() < Duration::from_millis(400));
    drop(first);
    drop(fixture);
}

#[cfg(feature = "native-server")]
#[test]
fn server_peer_probe_detects_timed_out_client_before_dispatch() {
    let name = name();
    let stop = Cancellation::new().unwrap();
    let (observed, result) = std::sync::mpsc::channel();
    thread::scope(|scope| {
        let worker = scope.spawn(|| {
            crate::server::listen(&name, false, &stop, |frame, reply| {
                match frame.header.parameter {
                    0 => {
                        // Establish an acknowledged connection and capture its
                        // liveness probe before starting the short deadline.
                        let peer = reply.peer_probe();
                        reply.send(ReplyHeader(1))?;
                        let _ = observed.send(peer);
                    }
                    1 => {
                        // Leave the next request unanswered. The client must
                        // time out and close this same connection.
                    }
                    _ => return Err(io::ErrorKind::InvalidData.into()),
                }
                Ok(())
            })
        });

        // Always stop and join the listener, including on setup failure. A
        // slow first worker schedule is not a failure of the liveness probe.
        let outcome = (|| -> io::Result<_> {
            let started = Instant::now();
            let mut client = loop {
                match HeaderClient::connect_with_timeout(&name, Duration::from_secs(5)) {
                    Ok(client) => break client,
                    Err(error) if started.elapsed() >= Duration::from_secs(5) => {
                        return Err(error);
                    }
                    Err(_) => thread::sleep(Duration::from_millis(10)),
                }
            };
            let ready = client.send(RequestHeader::new(Command::Echo, 0, 1))?;
            let peer = result
                .recv_timeout(Duration::from_secs(5))
                .map_err(io::Error::other)?;
            let before = peer.connected();
            client.timeout = Duration::from_millis(100);
            let reply = client.send(RequestHeader::new(Command::Echo, 1, 1));
            let disconnected = !client.transport.connected();
            let after = peer.connected();
            Ok((ready, before, reply, disconnected, after))
        })();
        stop.signal();
        worker.join().unwrap().unwrap();
        let (ready, before, reply, disconnected, after) = outcome.unwrap();
        assert_eq!(ready, ReplyHeader(1));
        assert!(before);
        assert_eq!(reply.unwrap_err().kind(), io::ErrorKind::TimedOut);
        assert!(disconnected);
        assert!(!after);
    });
}

#[cfg(feature = "native-server")]
#[test]
fn server_keeps_pipe_name_available_during_rapid_reconnects() {
    let name = name();
    let stop = Cancellation::new().unwrap();
    thread::scope(|scope| {
        let worker = scope.spawn(|| {
            crate::server::listen(&name, false, &stop, |frame, reply| {
                reply.send(ReplyHeader(frame.header.session_id))
            })
        });
        let exercise = (|| -> io::Result<_> {
            let started = Instant::now();
            let mut first = loop {
                match HeaderClient::connect_with_timeout(&name, Duration::from_secs(5)) {
                    Ok(client) => break client,
                    Err(error) if started.elapsed() >= Duration::from_secs(5) => {
                        return Err(error);
                    }
                    Err(_) => thread::sleep(Duration::from_millis(10)),
                }
            };
            let ack = first.send(RequestHeader::new(Command::Echo, 0, 1))?;
            if ack != ReplyHeader(1) {
                return Err(io::ErrorKind::InvalidData.into());
            }
            drop(first);

            // Do not retry NotFound: a started listener must remain reachable
            // when a short-lived client closes the previous last instance.
            for id in 2..=129 {
                let mut client = HeaderClient::connect_with_timeout(&name, Duration::from_secs(5))?;
                let ack = client.send(RequestHeader::new(Command::Echo, 0, id))?;
                if ack != ReplyHeader(id) {
                    return Err(io::ErrorKind::InvalidData.into());
                }
            }

            // A client may connect and close before the server posts
            // ConnectNamedPipe. The following connection must still work.
            for id in 130..=145 {
                drop(HeaderClient::connect_with_timeout(
                    &name,
                    Duration::from_secs(5),
                )?);
                let mut client = HeaderClient::connect_with_timeout(&name, Duration::from_secs(5))?;
                if client.send(RequestHeader::new(Command::Echo, 0, id))? != ReplyHeader(id) {
                    return Err(io::ErrorKind::InvalidData.into());
                }
            }

            // Stop must cancel outstanding idle reads as well as the
            // prefabricated worker that has not acquired a connection yet.
            let mut held = Vec::new();
            for id in 146..=161 {
                let mut client = HeaderClient::connect_with_timeout(&name, Duration::from_secs(5))?;
                if client.send(RequestHeader::new(Command::Echo, 0, id))? != ReplyHeader(id) {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                held.push(client);
            }
            Ok(held)
        })();
        stop.signal();
        worker.join().unwrap().unwrap();
        drop(exercise.unwrap());
    });
}

#[test]
fn message_client_accepts_full_legacy_body_and_clears_it_on_header_reply() {
    let name = name();
    let fixture = server(&name);
    let worker = thread::spawn(move || {
        accept(&fixture);
        read(&fixture, &mut [0; 12]).unwrap();
        let mut reply = [0u8; crate::MAX_BODY_BYTES + 4];
        reply[0] = 1;
        // Raw UTF-16, including a surrogate and embedded NUL.
        reply[4..8].copy_from_slice(&[0, 0xd8, 0, 0]);
        *reply.last_chunk_mut::<2>().unwrap() = [0xff, 0xff];
        write(&fixture, &reply).unwrap();
        read(&fixture, &mut [0; 12]).unwrap();
        write(&fixture, &[0; 4]).unwrap();
        flush(&fixture);
    });
    let mut client = MessageClient::new(&name);
    let header = RequestHeader::new(Command::ProcessKeyEvent, 0, 7);
    assert_eq!(
        client
            .transact(header, &[], Duration::from_secs(3))
            .unwrap(),
        ReplyHeader(1)
    );
    assert_eq!(client.response().len(), crate::MAX_BODY_BYTES / 2);
    assert_eq!(&client.response()[..2], &[0xd800, 0]);
    assert_eq!(client.response().last(), Some(&0xffff));
    assert_eq!(
        client
            .transact(header, &[], Duration::from_secs(3))
            .unwrap(),
        ReplyHeader(0)
    );
    assert!(client.response().is_empty());
    worker.join().unwrap();
}

#[test]
fn message_client_rejects_partial_utf16_reply_without_retaining_stale_data() {
    let name = name();
    let fixture = server(&name);
    let worker = thread::spawn(move || {
        accept(&fixture);
        read(&fixture, &mut [0; 12]).unwrap();
        write(&fixture, &[1, 0, 0, 0, 0]).unwrap();
    });
    let mut client = MessageClient::new(&name);
    let result = client.transact(
        RequestHeader::new(Command::Echo, 0, 1),
        &[],
        Duration::from_secs(3),
    );
    assert_eq!(
        result.unwrap_err().raw_os_error(),
        Some(windows_sys::Win32::Foundation::ERROR_INVALID_DATA as i32)
    );
    assert!(!client.connected());
    assert!(client.response().is_empty());
    worker.join().unwrap();
}
