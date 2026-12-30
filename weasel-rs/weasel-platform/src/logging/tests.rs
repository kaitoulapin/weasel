use super::*;

#[test]
fn rotates_and_keeps_only_three_archives() {
    let root = tempfile::tempdir().unwrap();
    let path = path(root.path(), Role::Server, 1);
    let mut writer = open_writer(&path, 64).unwrap();
    for n in 0..100 {
        writer
            .write_all(format!("{n:03} {}\n", "x".repeat(40)).as_bytes())
            .unwrap();
    }
    writer.flush().unwrap();
    drop(writer);
    let files: Vec<_> = fs::read_dir(root.path()).unwrap().flatten().collect();
    assert_eq!(files.len(), HISTORY + 1);
    assert!(fs::read_to_string(&path).unwrap().contains("099"));
    assert!(
        files
            .iter()
            .all(|entry| entry.metadata().unwrap().len() <= 64)
    );
}

#[test]
fn rotation_failure_does_not_append_past_limit() {
    use std::os::windows::fs::OpenOptionsExt;
    let root = tempfile::tempdir().unwrap();
    let path = path(root.path(), Role::Server, 1);
    let archive = root.path().join("server-1.log.1");
    fs::write(&archive, b"locked").unwrap();
    let _lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(archive)
        .unwrap();
    let mut writer = open_writer(&path, 64).unwrap();
    writer.write_all(&[b'x'; 64]).unwrap();
    writer.flush().unwrap();
    assert!(writer.write_all(b"must not grow").is_err());
    assert!(fs::metadata(path).map_or(true, |meta| meta.len() <= 64));
}

#[cfg(feature = "logging")]
#[test]
fn saturated_async_writer_drops_instead_of_blocking_producer() {
    use std::sync::mpsc;
    struct Stall {
        entered: Option<mpsc::Sender<()>>,
        release: mpsc::Receiver<()>,
    }
    impl Write for Stall {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            if let Some(entered) = self.entered.take() {
                entered.send(()).unwrap();
                self.release.recv().unwrap();
            }
            Ok(data.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let (mut writer, guard) = tracing_appender::non_blocking::NonBlockingBuilder::default()
        .buffered_lines_limit(1)
        .lossy(true)
        .finish(Stall {
            entered: Some(entered_tx),
            release: release_rx,
        });
    writer.write_all(b"first\n").unwrap();
    entered_rx.recv_timeout(Duration::from_secs(3)).unwrap();
    writer.write_all(b"second\n").unwrap();
    writer.write_all(b"third\n").unwrap();
    assert_eq!(writer.error_counter().dropped_lines(), 1);
    release_tx.send(()).unwrap();
    drop(guard);
}

#[cfg(feature = "logging")]
#[test]
#[ignore = "advisory structured logging stress with bounded real files"]
fn structured_logging_burst() {
    let root = tempfile::tempdir().unwrap();
    let path = path(root.path(), Role::Server, 1);
    let (writer, guard) = tracing_appender::non_blocking::NonBlockingBuilder::default()
        .lossy(true)
        .buffered_lines_limit(128)
        .finish(open_writer(&path, 16 * 1024).unwrap());
    let counter = writer.error_counter();
    let sub = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(writer)
        .finish();
    let began = std::time::Instant::now();
    tracing::subscriber::with_default(sub, || {
        for request in 0..20_000 {
            tracing::info!(target: "rabbit::stress", pid = std::process::id(),
                session = 1, request, "synthetic diagnostic event");
        }
    });
    let elapsed = began.elapsed();
    drop(guard);
    let files: Vec<_> = fs::read_dir(root.path()).unwrap().flatten().collect();
    let size: u64 = files
        .iter()
        .map(|file| file.metadata().unwrap().len())
        .sum();
    assert!(files.len() <= HISTORY + 1 && size > 0);
    assert!(
        files
            .iter()
            .all(|file| file.metadata().unwrap().len() <= 16 * 1024)
    );
    println!(
        "logging_burst events=20000 elapsed_us={} dropped={} retained_files={} retained_bytes={size}",
        elapsed.as_micros(),
        counter.dropped_lines(),
        files.len()
    );
}

#[test]
fn cleanup_only_recognized_inactive_sessions() {
    let root = tempfile::tempdir().unwrap();
    let session = std::process::id().wrapping_add(500_000);
    let active = session + 1;
    let old = session + 2;
    let _guard = lease(root.path(), Role::Renderer, active).unwrap().unwrap();
    let kept = path(root.path(), Role::Server, session);
    let live = path(root.path(), Role::Renderer, active);
    let expired = path(root.path(), Role::Server, old);
    let unknown = root.path().join("notes.log");
    for name in [&kept, &live, &expired, &unknown] {
        fs::write(name, b"x").unwrap();
    }
    cleanup(
        root.path(),
        session,
        SystemTime::now() + Duration::from_secs(1),
        Duration::ZERO,
    );
    assert!(kept.exists() && live.exists() && unknown.exists());
    assert!(!expired.exists());
}
