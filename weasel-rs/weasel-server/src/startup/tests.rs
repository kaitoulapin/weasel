use super::*;

const ENABLE: u32 = 40013;
const DISABLE: u32 = 40014;

fn run(args: &str, connections: &[bool]) -> (Next, Vec<RequestHeader>, Vec<std::time::Duration>) {
    let mut replies = connections.iter().copied();
    let mut requests = Vec::new();
    let mut sleeps = Vec::new();
    let next = coordinate(
        &args.encode_utf16().collect::<Vec<_>>(),
        ENABLE,
        DISABLE,
        |request| {
            requests.push(request);
            replies.next().expect("unexpected attempt")
        },
        || false,
        |duration| sleeps.push(duration),
    );
    assert!(replies.next().is_none());
    (next, requests, sleeps)
}

#[test]
fn directories_do_not_contact_or_restart_the_server() {
    for (args, expected) in [
        ("/userdir", Next::OpenUserDirectory),
        ("/weaseldir", Next::OpenInstallDirectory),
    ] {
        assert_eq!(run(args, &[]), (expected, vec![], vec![]));
    }
}

#[test]
fn quit_and_ascii_only_send_the_original_header() {
    for available in [false, true] {
        for (args, command, parameter) in [
            ("/q", Command::ShutdownServer, 0),
            ("/quit", Command::ShutdownServer, 0),
            ("/ascii", Command::TrayCommand, ENABLE),
            ("/nascii", Command::TrayCommand, DISABLE),
        ] {
            assert_eq!(
                run(args, &[available]),
                (
                    Next::Exit,
                    vec![RequestHeader::new(command, parameter, 0)],
                    vec![]
                )
            );
        }
    }
}

#[test]
fn exact_raw_command_line_and_restart_policy() {
    let shutdown = RequestHeader::new(Command::ShutdownServer, 0, 0);
    for args in ["", "/UPDATE", "/q ", "/unknown", "\"/quit\"", "/q /update"] {
        assert_eq!(run(args, &[false]), (Next::Run, vec![shutdown], vec![]));
    }
    assert_eq!(
        run("/update", &[false]),
        (Next::RunWithUpdate, vec![shutdown], vec![])
    );
    assert_eq!(
        run("/update", &[true, true, false]),
        (
            Next::RunWithUpdate,
            vec![shutdown; 3],
            vec![RESTART_DELAY; 2]
        )
    );
    assert_eq!(
        run("", &[true; RESTART_ATTEMPTS + 1]),
        (
            Next::Exit,
            vec![shutdown; RESTART_ATTEMPTS + 1],
            vec![RESTART_DELAY; RESTART_ATTEMPTS]
        )
    );
}

#[test]
fn restart_waits_for_mutex_after_the_pipe_disappears() {
    let mut pipe = [true, false, false].into_iter();
    let mut mutex = [true, false].into_iter();
    let mut sleeps = 0;
    assert_eq!(
        coordinate(
            &[],
            ENABLE,
            DISABLE,
            |_| pipe.next().unwrap(),
            || mutex.next().unwrap(),
            |_| sleeps += 1,
        ),
        Next::Run
    );
    assert_eq!(sleeps, 2);
    assert!(pipe.next().is_none());
    assert!(mutex.next().is_none());
}

#[test]
fn failed_shutdown_connection_does_not_spawn_against_existing_instance() {
    assert_eq!(
        coordinate(
            &[],
            ENABLE,
            DISABLE,
            |_| false,
            || true,
            |_| panic!("no retries")
        ),
        Next::Exit
    );
}
