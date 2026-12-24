use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use weasel_ipc::{
    Command, ReplyHeader,
    server::{self, Cancellation},
};

fn name(kind: &str) -> Vec<u16> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!(
        "{kind}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
    .encode_utf16()
    .collect()
}

#[test]
fn singleton_rejects_duplicate_and_releases_on_drop() {
    let name = name("Local\\WeaselServerInstanceTest");
    assert!(!InstanceGuard::present(&name));
    let first = InstanceGuard::acquire(&name).unwrap();
    assert!(InstanceGuard::present(&name));
    assert_eq!(
        InstanceGuard::acquire(&name).err().unwrap().raw_os_error(),
        Some(ERROR_ALREADY_EXISTS as i32)
    );
    drop(first);
    assert!(!InstanceGuard::present(&name));
    assert!(InstanceGuard::acquire(&name).is_ok());
    assert!(InstanceGuard::acquire(&[]).is_err());
    assert!(InstanceGuard::acquire(&[65, 0]).is_err());
}

#[test]
fn startup_control_uses_the_real_named_pipe_listener() {
    let name = name(r"\\.\pipe\WeaselServerStartupTest");
    let stop = Cancellation::new().unwrap();
    let calls = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        // On failure, wake the listener before scope joins it.
        struct StopOnDrop<'a>(&'a Cancellation);
        impl Drop for StopOnDrop<'_> {
            fn drop(&mut self) {
                self.0.signal();
            }
        }
        let worker = scope.spawn(|| {
            server::listen(&name, false, &stop, |frame, reply| {
                calls.lock().unwrap().push(frame.header);
                reply.send(ReplyHeader(0))?;
                if frame.header.command() == Some(Command::ShutdownServer) {
                    stop.signal();
                }
                Ok(())
            })
        });
        let _cancel = StopOnDrop(&stop);
        let deadline = Instant::now() + Duration::from_secs(5);
        // Probe a unique pipe, never the user's live service.
        loop {
            if HeaderClient::connect(&name).is_ok() {
                break;
            }
            assert!(Instant::now() < deadline, "listener did not start");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(send_control(
            &name,
            RequestHeader::new(Command::TrayCommand, 40013, 0)
        ));
        let result = coordinate(
            &"/update".encode_utf16().collect::<Vec<_>>(),
            40013,
            40014,
            |request| send_control(&name, request),
            || false,
            std::thread::sleep,
        );
        assert_eq!(result, Next::RunWithUpdate);
        worker.join().unwrap().unwrap();
        assert_eq!(
            *calls.lock().unwrap(),
            [
                RequestHeader::new(Command::TrayCommand, 40013, 0),
                RequestHeader::new(Command::ShutdownServer, 0, 0)
            ]
        );
    });
}
