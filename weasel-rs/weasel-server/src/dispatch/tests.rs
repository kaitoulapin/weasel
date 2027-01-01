use super::*;
use std::cell::RefCell;

#[test]
fn all_native_routes_and_legacy_acknowledgements() {
    use Command as C;
    use Operation as Op;
    let cases = [
        (C::Echo, Op::FindSession, 13),
        (C::StartSession, Op::StartSession, 13),
        (C::EndSession, Op::EndSession, 13),
        (C::ProcessKeyEvent, Op::ProcessKey, 13),
        (C::FocusIn, Op::FocusIn, 0),
        (C::FocusOut, Op::FocusOut, 0),
        (C::UpdateInputPosition, Op::InputPosition, 0),
        (C::StartMaintenance, Op::StartMaintenance, 0),
        (C::EndMaintenance, Op::EndMaintenance, 0),
        (C::CommitComposition, Op::CommitComposition, 0),
        (C::ClearComposition, Op::ClearComposition, 0),
        (C::SelectCandidate, Op::SelectCandidate, 0),
        (C::HighlightCandidate, Op::HighlightCandidate, 0),
        (C::ChangePage, Op::ChangePage, 0),
        (C::TrayCommand, Op::TrayCommand, 13),
        (C::ReloadRenderPreferences, Op::ReloadRenderPreferences, 13),
        (C::ReloadFrontendConfig, Op::ReloadFrontendConfig, 13),
    ];
    let dispatcher = Dispatcher::default();
    for (command, op, ack) in cases {
        let mut calls = 0;
        dispatcher
            .handle(
                RequestHeader::new(command, 0x12345678, 42),
                &mut calls,
                || false,
                |request, calls| {
                    assert_eq!(request.operation, op);
                    assert_eq!(request.session_id, 42);
                    assert_eq!(
                        request.parameter,
                        if op == Op::ChangePage { 1 } else { 0x12345678 }
                    );
                    assert_eq!(dispatcher.try_run(|| ()), None);
                    *calls += 1;
                    Ok(Outcome::<()>::value(13))
                },
                |value, rollback, calls| {
                    assert!(rollback.is_none());
                    assert_eq!(value, ack);
                    assert_eq!(dispatcher.try_run(|| ()), Some(()));
                    *calls += 1;
                    Ok(())
                },
                || panic!("unexpected shutdown"),
            )
            .unwrap();
        assert_eq!(calls, 2);
    }
}

#[test]
fn shutdown_is_posted_after_reply_attempt_even_on_failure() {
    let dispatcher = Dispatcher::default();
    for failed in [false, true] {
        let steps = RefCell::new(Vec::new());
        let result = dispatcher.handle(
            RequestHeader::new(Command::ShutdownServer, 0, 0),
            &mut (),
            || false,
            |_, _| panic!("no native request expected"),
            |ack, rollback: Option<()>, _| {
                assert!(rollback.is_none());
                assert_eq!(ack, 0);
                assert_eq!(dispatcher.try_run(|| ()), Some(()));
                steps.borrow_mut().push("reply");
                if failed {
                    Err(io::ErrorKind::BrokenPipe.into())
                } else {
                    Ok(())
                }
            },
            || steps.borrow_mut().push("shutdown"),
        );
        assert_eq!(result.is_err(), failed);
        assert_eq!(*steps.borrow(), ["reply", "shutdown"]);
    }
}

#[test]
fn unknown_and_cancelled_requests_have_no_native_effect() {
    let dispatcher = Dispatcher::default();
    let header = RequestHeader {
        command_id: 0xffffffff,
        parameter: 0,
        session_id: 0,
    };
    dispatcher
        .handle(
            header,
            &mut (),
            || false,
            |_, _| panic!("unknown"),
            |ack, rollback: Option<()>, _| {
                assert!(rollback.is_none());
                assert_eq!(ack, 0);
                Ok(())
            },
            || panic!("unknown shutdown"),
        )
        .unwrap();
    dispatcher
        .handle(
            RequestHeader::new(Command::ProcessKeyEvent, 0, 0),
            &mut (),
            || true,
            |_, _| panic!("cancelled"),
            |_, _: Option<()>, _| panic!("cancelled reply"),
            || panic!("cancelled shutdown"),
        )
        .unwrap();
}

#[test]
fn packed_key_and_position_preserve_native_bits() {
    let key = plan(RequestHeader::new(Command::ProcessKeyEvent, 0xabcd1234, 7))
        .invocation
        .unwrap();
    assert_eq!((key.keycode, key.modifiers), (0x1234, 0xabcd));
    for scale in [1, 2] {
        for coordinate in -2048i32..=2047 {
            for height in [0, 1, 127] {
                let bits = (coordinate as u32) & 0xfff;
                let raw =
                    bits | (bits << 12) | (height << 24) | (if scale == 2 { 1 << 31 } else { 0 });
                let rect = InputPosition::decode(raw);
                assert_eq!(rect.left, coordinate * scale);
                assert_eq!(rect.top, coordinate * scale);
                assert_eq!(rect.right, rect.left + 6);
                assert_eq!(rect.bottom, rect.top + height as i32 * scale);
            }
        }
    }
}

#[test]
fn resource_rollback_token_reaches_the_sender_outside_the_gate() {
    let dispatcher = Dispatcher::default();
    let mut observed = false;
    let result = dispatcher.handle(
        RequestHeader::new(Command::StartSession, 0, 0),
        &mut (),
        || false,
        |_, _| Ok(Outcome::with_rollback(17, "unacknowledged session")),
        |value, rollback, _| {
            assert_eq!(value, 17);
            assert_eq!(rollback, Some("unacknowledged session"));
            assert_eq!(dispatcher.try_run(|| ()), Some(()));
            observed = true;
            Err(io::ErrorKind::BrokenPipe.into())
        },
        || panic!("not a shutdown"),
    );
    assert!(observed && result.is_err());
}

#[test]
fn maintenance_replies_without_waiting_for_the_occupied_engine() {
    use std::{sync::mpsc, thread, time::Duration};
    let dispatcher = Dispatcher::default();
    thread::scope(|scope| {
        let (entered, ready) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let dispatcher = &dispatcher;
        scope.spawn(move || {
            dispatcher
                .handle(
                    RequestHeader::new(Command::EndMaintenance, 0, 0),
                    &mut (),
                    || false,
                    |_, _| {
                        entered.send(()).unwrap();
                        wait.recv_timeout(Duration::from_secs(3)).unwrap();
                        Ok(Outcome::<()>::value(0))
                    },
                    |_, _, _| Ok(()),
                    || {},
                )
                .unwrap();
        });
        ready.recv_timeout(Duration::from_secs(2)).unwrap();
        let (reply, received) = mpsc::channel();
        scope.spawn(move || {
            for command in [
                Command::Echo,
                Command::ProcessKeyEvent,
                Command::StartSession,
                Command::FocusOut,
            ] {
                dispatcher
                    .handle(
                        RequestHeader::new(command, 0, 4),
                        &mut (),
                        || false,
                        |_, _| panic!("maintenance must not touch the engine"),
                        |ack, _: Option<()>, _| {
                            assert_eq!(ack, 0);
                            Ok(())
                        },
                        || {},
                    )
                    .unwrap();
            }
            reply.send(()).unwrap();
        });
        let responded = received.recv_timeout(Duration::from_millis(500));
        release.send(()).unwrap();
        assert!(
            responded.is_ok(),
            "input requests waited behind maintenance"
        );
    });
    assert_eq!(dispatcher.try_run(|| 42), Some(42));
}

#[test]
fn pending_maintenance_wakes_existing_waiters_and_preserves_normal_serialization() {
    use std::{sync::mpsc, thread, time::Duration};
    let gate = Gate::default();
    thread::scope(|scope| {
        let held = gate.acquire(Access::Control).unwrap();
        let (begun, started) = mpsc::channel();
        let (reply, result) = mpsc::channel();
        let gate = &gate;
        scope.spawn(move || {
            begun.send(()).unwrap();
            reply.send(gate.acquire(Access::Input).is_some()).unwrap();
        });
        started.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(result.recv_timeout(Duration::from_millis(50)).is_err());
        let maintenance = gate.maintenance();
        assert!(!result.recv_timeout(Duration::from_millis(500)).unwrap());
        drop(held);
        drop(maintenance);
    });
    gate.set_suspended(true);
    assert!(gate.acquire(Access::Input).is_none());
    assert!(gate.acquire(Access::WhileSuspended).is_some());
    gate.set_suspended(false);
    assert!(gate.acquire(Access::Input).is_some());
}

#[test]
fn live_probe_is_independent_of_busy_engine_and_respects_maintenance() {
    let dispatcher = Dispatcher::default();
    let held = dispatcher.gate.acquire(Access::Input).unwrap();
    assert_eq!(dispatcher.probe_session(41, true), 41);
    assert_eq!(dispatcher.probe_session(41, false), 0);
    let maintenance = dispatcher.gate.maintenance();
    assert_eq!(dispatcher.probe_session(41, true), 0);
    drop(maintenance);
    drop(held);
    dispatcher.gate.set_suspended(true);
    assert_eq!(dispatcher.probe_session(41, true), 0);
}

#[test]
fn cold_session_admission_is_bounded_when_engine_is_busy() {
    use std::time::{Duration, Instant};
    let dispatcher = Dispatcher::default();
    let held = dispatcher.gate.acquire(Access::Input).unwrap();
    let start = Instant::now();
    dispatcher
        .handle(
            RequestHeader::new(Command::StartSession, 0, 0),
            &mut (),
            || false,
            |_, _| panic!("must not create a queued cold session"),
            |ack, _: Option<()>, _| {
                assert_eq!(ack, 0);
                Ok(())
            },
            || {},
        )
        .unwrap();
    assert!(start.elapsed() < Duration::from_secs(1));
    drop(held);
}
