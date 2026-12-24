use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

#[test]
fn stop_joins_callbacks_and_allows_restart() {
    let runtime = Runtime::default();
    let finished = Arc::new(AtomicUsize::new(0));
    // Each job only returns after cancellation; the owner must wait for its
    // callback before releasing the native context or starting another job.
    for expected in 1..=3 {
        let completed = Arc::clone(&finished);
        runtime
            .start(move |_, stop| {
                while !stop.requested() {
                    std::thread::yield_now();
                }
                completed.fetch_add(1, Ordering::SeqCst);
            })
            .unwrap();
        assert_eq!(
            runtime
                .start(|_, _| panic!("duplicate worker"))
                .unwrap_err()
                .raw_os_error(),
            Some(ERROR_ALREADY_EXISTS as i32)
        );
        runtime.stop().unwrap();
        runtime.stop().unwrap();
        assert_eq!(finished.load(Ordering::SeqCst), expected);
    }
}

#[test]
fn dropping_runtime_stops_and_joins() {
    let completed = Arc::new(AtomicUsize::new(0));
    let runtime = Runtime::default();
    let worker = Arc::clone(&completed);
    runtime
        .start(move |_, stop| {
            while !stop.requested() {
                std::thread::yield_now();
            }
            worker.fetch_add(1, Ordering::SeqCst);
        })
        .unwrap();
    drop(runtime);
    assert_eq!(completed.load(Ordering::SeqCst), 1);
}

#[test]
fn panicking_listener_can_still_be_joined_and_restarted() {
    let runtime = Runtime::default();
    runtime
        .start(|_, _| panic!("isolated worker failure"))
        .unwrap();
    assert!(runtime.stop().is_err());
    runtime.start(|_, _| {}).unwrap();
    runtime.stop().unwrap();
}
