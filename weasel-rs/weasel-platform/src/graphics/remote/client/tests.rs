use super::*;
#[tokio::test(flavor = "current_thread")]
async fn initial_pipe_open_waits_for_delayed_endpoint_and_cancels_on_close() {
    use tokio::net::windows::named_pipe::ServerOptions;
    let name = format!(
        r"\\.\pipe\RabbitRendererColdTest-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    let (tx, rx) = watch::channel(None);
    // Poll the actual client before the endpoint exists. Creating it later
    // must not require a new stream or turn a wait into a render failure.
    let open = open_renderer_pipe(&name, &rx);
    tokio::pin!(open);
    tokio::select! {
        result = &mut open => panic!("premature endpoint result: {result:?}"),
        _ = tokio::time::sleep(Duration::from_millis(100)) => {}
    }
    let server = ServerOptions::new()
        .first_pipe_instance(true)
        .create(&name)
        .unwrap();
    let (client, connected) = tokio::join!(open, server.connect());
    assert!(client.is_ok());
    connected.unwrap();
    drop(client);
    drop(server);
    drop(tx);
    assert_eq!(open_renderer_pipe(&name, &rx).await.unwrap_err(), "closed");
}

#[test]
fn slot_capacity_tracks_candidate_extent() {
    assert_eq!(slot_capacity(396, 80), Some(MIN_SLOT_BYTES));
    assert_eq!(slot_capacity(1, 1), Some(MIN_SLOT_BYTES));
    assert_eq!(slot_capacity(512, 128), Some(MIN_SLOT_BYTES));
    assert_eq!(slot_capacity(513, 128), Some(MIN_SLOT_BYTES * 2));
    assert_eq!(slot_capacity(8192, 2048), Some(MAX_SURFACE_BYTES));
    assert_eq!(slot_capacity(8192, 2049), None);
    assert_eq!(slot_capacity(8193, 1), None);
    assert_eq!(slot_capacity(0, 10), None);
    assert_eq!(slot_capacity(-1, 10), None);
    assert_eq!(slot_capacity(i32::MAX, i32::MAX), None);
}

#[test]
fn retention_tracks_successful_presentation_and_strict_policy() {
    let mut remote = RemotePresenter::default();
    assert!(!remote.retains_content(false));
    remote.mark_local();
    assert!(!remote.retains_content(false));
    remote.mark_local_presented();
    assert!(remote.retains_content(false));
    assert!(!remote.retains_content(true));
    remote.mark_blank();
    assert!(!remote.retains_content(false));
    remote.shown = true;
    assert!(remote.retains_content(true));
    remote.invalidate_presentation();
    assert!(!remote.retains_content(true));
}

#[tokio::test(flavor = "current_thread")]
async fn last_presentation_report_survives_owner_close() {
    let stream = StreamId {
        session: 1,
        connection_epoch: 1,
        context_generation: 1,
        window_generation: 1,
        surface_generation: 1,
    };
    let id = FrameId {
        stream: Some(stream),
        revision: 3,
        input_revision: 3,
    };
    let (tx, mut reports) = watch::channel(None);
    tx.send_replace(Some(PresentationReport {
        id,
        surface: false,
        error: None,
    }));
    drop(tx);
    let (client, server) = tokio::io::duplex(1024);
    let mut writer = Writer::new(client);
    let mut reader = Reader::new(server);
    let mut last = None;
    flush_report(&mut reports, &mut last, &mut writer)
        .await
        .unwrap();
    assert_eq!(
        reader
            .receive(Duration::from_secs(1))
            .await
            .unwrap()
            .payload,
        Some(Payload::CopyPresented(id))
    );
    assert_eq!(
        last,
        Some(PresentationReport {
            id,
            surface: false,
            error: None
        })
    );
}
