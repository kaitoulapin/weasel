use super::{slots::*, wire::*};

fn stream() -> StreamId {
    StreamId {
        session: 9,
        connection_epoch: 1,
        context_generation: 2,
        window_generation: 3,
        surface_generation: 4,
    }
}
fn id(revision: u64, input_revision: u64) -> FrameId {
    FrameId {
        stream: Some(stream()),
        revision,
        input_revision,
    }
}
fn snapshot(id: FrameId) -> RenderSnapshot {
    RenderSnapshot {
        id: Some(id),
        content: Some(Content {
            candidates: vec![Text {
                units: utf16le(&[0x4e2d, 0xd800]),
                attributes: vec![],
            }],
            ..Default::default()
        }),
        status: Some(Status::default()),
        style: Some(StyleSnapshot::default()),
        anchor: Some(Rect {
            left: -10,
            top: 80,
            right: 0,
            bottom: 100,
        }),
        work_area: Some(Rect {
            left: -100,
            top: 0,
            right: 200,
            bottom: 200,
        }),
        dpi: 192,
        ..Default::default()
    }
}
fn ready(lease: Lease) -> FrameReady {
    FrameReady {
        lease: Some(lease),
        width: 128,
        height: 64,
        candidate_hits: vec![Rect {
            left: 10,
            top: 5,
            right: 118,
            bottom: 59,
        }],
        ..Default::default()
    }
}
fn offer() -> SurfaceOffer {
    SurfaceOffer {
        extent: None,
        stream: Some(stream()),
        kind: TransportKind::Dx12Surface as i32,
        slots: vec![
            SlotOffer {
                slot: 0,
                recipient_handle: 0x1234,
                source_handle: 0,
                byte_capacity: 0,
            },
            SlotOffer {
                slot: 1,
                recipient_handle: 0x5678,
                source_handle: 0,
                byte_capacity: 0,
            },
        ],
    }
}
fn request(r: &mut RendererPool, p: &mut PresenterState, revision: u64) {
    let id = id(revision, revision);
    p.request(id).unwrap();
    r.submit(snapshot(id)).unwrap();
}
fn lease(r: &mut RendererPool, revision: u64) -> Lease {
    let (lease, snap) = r.take_next().unwrap();
    assert_eq!(snap.id.unwrap().revision, revision);
    assert_eq!(lease.id, snap.id);
    assert!(r.complete(&ready(lease)).unwrap());
    lease
}
fn roundtrip(payload: Payload) {
    let e = Envelope::new(payload);
    let bytes = e.encode_packet().unwrap();
    assert_eq!(Envelope::decode_packet(&bytes).unwrap(), e);
}
#[test]
fn protobuf_roundtrips_all_messages_and_raw_utf16() {
    let key = id(7, 6);
    let lease = Lease {
        id: Some(key),
        slot: 0,
    };
    roundtrip(Payload::Offer(offer()));
    roundtrip(Payload::Connect(Connect {
        extent: None,
        stream: Some(stream()),
        transport: TransportKind::Dx12Surface as i32,
        gpu: GpuApi::Dx12 as i32,
        byte_capacity: 0,
        renderer: RendererKind::Vello as i32,
        d2d_cpu_first: false,
        allow_pull_handles: false,
    }));
    roundtrip(Payload::Snapshot(Box::new(snapshot(key))));
    roundtrip(Payload::Ready(ready(lease)));
    roundtrip(Payload::Applied(lease));
    roundtrip(Payload::CopyPresented(key));
    roundtrip(Payload::CopyRejected(CopyRejection {
        id: Some(key),
        reason: CopyRejectReason::Geometry as i32,
    }));
    roundtrip(Payload::Release(FrameRelease {
        lease: Some(lease),
        kind: ReleaseKind::Retired as i32,
    }));
    roundtrip(Payload::Hide(key));
    roundtrip(Payload::Close(stream()));
    assert_eq!(
        decode_utf16le(&utf16le(&[0, 0xd800, 0xdc00, 0xffff])),
        Some(vec![0, 0xd800, 0xdc00, 0xffff])
    );
    assert_eq!(decode_utf16le(&[1]), None);
}
#[test]
fn oversized_malformed_unknown_and_cross_bitness_values() {
    use prost::Message;
    let e = Envelope::new(Payload::Close(stream()));
    let packet = e.encode_packet().unwrap();
    for n in 0..packet.len() {
        assert!(Envelope::decode_packet(&packet[..n]).is_err());
    }
    assert_eq!(
        packet_len(u32::MAX.to_le_bytes()),
        Err(WireError::InvalidLength)
    );
    assert_eq!(packet_len([0; 4]), Err(WireError::InvalidLength));
    let mut wrong = e.clone();
    wrong.version = 99;
    let bytes = wrong.encode_to_vec();
    let mut invalid = (bytes.len() as u32).to_le_bytes().to_vec();
    invalid.extend(bytes);
    assert_eq!(
        Envelope::decode_packet(&invalid),
        Err(WireError::InvalidMessage)
    );
    let mut offer = offer();
    offer.slots[1].recipient_handle = 0x1234;
    assert!(
        Envelope::new(Payload::Offer(offer))
            .encode_packet()
            .is_err()
    );
    let mut frame = ready(Lease {
        id: Some(id(1, 1)),
        slot: 0,
    });
    frame.width = u32::MAX;
    frame.height = u32::MAX;
    assert!(
        Envelope::new(Payload::Ready(frame))
            .encode_packet()
            .is_err()
    );
    let mut frame = ready(Lease {
        id: Some(id(1, 1)),
        slot: 0,
    });
    frame.candidate_hits[0].right = 130;
    assert!(
        Envelope::new(Payload::Ready(frame))
            .encode_packet()
            .is_err()
    );
    let mut offer = self::offer();
    offer.slots[1].recipient_handle = 0x1_0000_0000;
    // Fixed-width wire field remains exact on i686; native recipient validates
    // representability before wrapping an actual Windows handle.
    roundtrip(Payload::Offer(offer));
}
#[test]
fn no_reuse_until_retired_even_after_apply() {
    let mut r = RendererPool::new(offer()).unwrap();
    let mut p = PresenterState::new(offer()).unwrap();
    request(&mut r, &mut p, 1);
    let a = lease(&mut r, 1);
    let frame = ready(a);
    assert!(p.can_apply(&frame).unwrap());
    r.applied(p.applied(frame).unwrap()).unwrap();
    assert_eq!(p.interactive_frame().unwrap().lease, Some(a));
    request(&mut r, &mut p, 2);
    assert!(p.interactive_frame().is_none());
    let b = lease(&mut r, 2);
    r.applied(p.applied(ready(b)).unwrap()).unwrap();
    assert_eq!(p.retiring().collect::<Vec<_>>(), [a]);
    request(&mut r, &mut p, 3);
    assert!(r.take_next().is_none());
    assert_eq!(
        r.release(FrameRelease {
            lease: Some(b),
            kind: ReleaseKind::Retired as i32
        }),
        Err(StateError::WrongSlotState)
    );
    r.release(p.retired(a).unwrap()).unwrap();
    let c = lease(&mut r, 3);
    assert_eq!(c.slot, a.slot);
    assert_ne!(c.id, a.id);
    assert_eq!(
        r.release(FrameRelease {
            lease: Some(a),
            kind: ReleaseKind::Retired as i32
        }),
        Err(StateError::WrongSlotState)
    );
    r.applied(p.applied(ready(c)).unwrap()).unwrap();
}
#[test]
fn latest_wins_and_already_published_stale_frames_require_discard_ack() {
    let mut r = RendererPool::new(offer()).unwrap();
    let mut p = PresenterState::new(offer()).unwrap();
    request(&mut r, &mut p, 1);
    let (rendering, _) = r.take_next().unwrap();
    for rev in 2..=1000 {
        request(&mut r, &mut p, rev);
    }
    assert!(!r.complete(&ready(rendering)).unwrap());
    let old = lease(&mut r, 1000);
    request(&mut r, &mut p, 1001);
    assert!(!p.can_apply(&ready(old)).unwrap());
    let current = lease(&mut r, 1001);
    request(&mut r, &mut p, 1002);
    assert!(r.take_next().is_none());
    r.release(p.discard(&ready(old)).unwrap()).unwrap();
    let newest = lease(&mut r, 1002);
    assert_ne!(newest.slot, current.slot);
    r.release(p.discard(&ready(current)).unwrap()).unwrap();
    assert!(p.can_apply(&ready(newest)).unwrap());
    r.applied(p.applied(ready(newest)).unwrap()).unwrap();
}
#[test]
fn hide_and_generation_changes_never_resurrect_a_window() {
    let mut r = RendererPool::new(offer()).unwrap();
    let mut p = PresenterState::new(offer()).unwrap();
    request(&mut r, &mut p, 1);
    let a = lease(&mut r, 1);
    r.applied(p.applied(ready(a)).unwrap()).unwrap();
    request(&mut r, &mut p, 2);
    let late = lease(&mut r, 2);
    let hide = id(3, 3);
    assert_eq!(p.hide(hide).unwrap(), Some(a));
    r.hide(hide).unwrap();
    assert!(!p.can_apply(&ready(late)).unwrap());
    assert!(p.interactive_frame().is_none());
    r.release(p.discard(&ready(late)).unwrap()).unwrap();
    r.release(p.retired(a).unwrap()).unwrap();
    assert!(r.take_next().is_none());
    assert_eq!(r.submit(snapshot(id(2, 2))), Err(StateError::StaleRevision));
    let foreign = FrameId {
        stream: Some(StreamId {
            context_generation: 55,
            ..stream()
        }),
        ..id(4, 4)
    };
    assert_eq!(r.submit(snapshot(foreign)), Err(StateError::WrongStream));
    request(&mut r, &mut p, 4);
    assert!(p.can_apply(&ready(lease(&mut r, 4))).unwrap());
    let mut other = PresenterState::new(SurfaceOffer {
        extent: None,
        stream: Some(StreamId {
            surface_generation: 5,
            ..stream()
        }),
        ..offer()
    })
    .unwrap();
    assert_eq!(other.request(id(4, 4)), Err(StateError::WrongStream));
}

#[cfg(feature = "render-transport")]
mod async_tests {
    use super::*;
    use crate::render::transport::{Reader, TransportError, Writer};
    use std::time::Duration;
    use tokio::io::{AsyncWriteExt, duplex, split};
    const DEADLINE: Duration = Duration::from_secs(2);

    #[tokio::test]
    async fn bounded_duplex_roundtrip_and_stall() {
        let (a, b) = duplex(32);
        let (a_read, a_write) = split(a);
        let (b_read, b_write) = split(b);
        let mut client = Writer::new(a_write);
        let mut server = Reader::new(b_read);
        let payload = Envelope::new(Payload::Snapshot(Box::new(snapshot(id(1, 1)))));
        let (sent, received) =
            tokio::join!(client.send(&payload, DEADLINE), server.receive(DEADLINE));
        sent.unwrap();
        assert_eq!(received.unwrap(), payload);
        let mut client_read = Reader::new(a_read);
        let mut server_write = Writer::new(b_write);
        let result = Envelope::new(Payload::Ready(ready(Lease {
            id: Some(id(1, 1)),
            slot: 1,
        })));
        let (sent, received) = tokio::join!(
            server_write.send(&result, DEADLINE),
            client_read.receive(DEADLINE)
        );
        sent.unwrap();
        assert_eq!(received.unwrap(), result);
        assert!(matches!(
            client_read.receive(Duration::from_millis(10)).await,
            Err(TransportError::Timeout)
        ));
        assert!(matches!(
            client_read.receive(DEADLINE).await,
            Err(TransportError::Io(_))
        ));
    }
    #[tokio::test]
    async fn rejects_large_prefix_before_allocating_and_cancel_poisoning() {
        let (mut a, b) = duplex(8);
        let mut reader = Reader::new(b);
        a.write_all(&u32::MAX.to_le_bytes()).await.unwrap();
        assert!(matches!(
            reader.receive(DEADLINE).await,
            Err(TransportError::Wire(WireError::InvalidLength))
        ));
        let (mut a, b) = duplex(8);
        let mut reader = Reader::new(b);
        a.write_all(&[1, 0]).await.unwrap();
        let result =
            tokio::time::timeout(Duration::from_millis(10), reader.receive(DEADLINE)).await;
        assert!(result.is_err());
        assert!(matches!(
            reader.receive(DEADLINE).await,
            Err(TransportError::Io(_))
        ));
        let (a, _b) = duplex(1);
        let mut writer = Writer::new(a);
        let packet = Envelope::new(Payload::Close(stream()));
        assert!(matches!(
            writer.send(&packet, Duration::from_millis(10)).await,
            Err(TransportError::Timeout)
        ));
        assert!(matches!(
            writer.send(&packet, DEADLINE).await,
            Err(TransportError::Io(_))
        ));
    }
    #[cfg(windows)]
    #[tokio::test]
    async fn real_session_local_named_pipe_round_trip() {
        use std::sync::atomic::{AtomicU32, Ordering};
        use tokio::net::windows::named_pipe::{ClientOptions, PipeMode, ServerOptions};
        static NEXT: AtomicU32 = AtomicU32::new(1);
        let name = format!(
            r"\\.\pipe\rabbit-render-probe-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let server = ServerOptions::new()
            .first_pipe_instance(true)
            .reject_remote_clients(true)
            .pipe_mode(PipeMode::Byte)
            .create(&name)
            .unwrap();
        let client = ClientOptions::new().open(&name).unwrap();
        tokio::time::timeout(DEADLINE, server.connect())
            .await
            .unwrap()
            .unwrap();
        let (ar, aw) = split(client);
        let (br, bw) = split(server);
        let mut a = Writer::new(aw);
        let mut b = Reader::new(br);
        let message = Envelope::new(Payload::Offer(offer()));
        let (sent, received) = tokio::join!(a.send(&message, DEADLINE), b.receive(DEADLINE));
        sent.unwrap();
        assert_eq!(received.unwrap(), message);
        let mut a = Reader::new(ar);
        let mut b = Writer::new(bw);
        let reply = Envelope::new(Payload::Ready(ready(Lease {
            id: Some(id(1, 1)),
            slot: 0,
        })));
        let (sent, received) = tokio::join!(b.send(&reply, DEADLINE), a.receive(DEADLINE));
        sent.unwrap();
        assert_eq!(received.unwrap(), reply);
    }
    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "invoked only by the separate-process fake presenter fixture"]
    async fn renderer_process_fixture() {
        use tokio::net::windows::named_pipe::ClientOptions;
        let Ok(name) = std::env::var("RABBIT_RENDER_TEST_PIPE") else {
            return;
        };
        let client = ClientOptions::new().open(&name).unwrap();
        let (read, write) = split(client);
        let mut reader = Reader::new(read);
        let mut writer = Writer::new(write);
        let Some(Payload::Offer(offer)) = reader.receive(DEADLINE).await.unwrap().payload else {
            panic!("expected offer")
        };
        let mut pool = RendererPool::new(offer).unwrap();
        loop {
            let payload = reader.receive(DEADLINE).await.unwrap().payload.unwrap();
            match payload {
                Payload::Snapshot(v) => pool.submit(*v).unwrap(),
                Payload::Applied(v) => pool.applied(v).unwrap(),
                Payload::Release(v) => pool.release(v).unwrap(),
                Payload::Hide(v) => pool.hide(v).unwrap(),
                Payload::Close(v) => {
                    assert_eq!(v, stream());
                    break;
                }
                _ => panic!("unexpected client message"),
            }
            if let Some((lease, _snapshot)) = pool.take_next() {
                let frame = ready(lease);
                if pool.complete(&frame).unwrap() {
                    writer
                        .send(&Envelope::new(Payload::Ready(frame)), DEADLINE)
                        .await
                        .unwrap();
                }
            }
        }
        println!("renderer fixture: {}-bit process", usize::BITS);
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn fake_presenter_separate_process_latest_wins_and_retirement() {
        use std::{
            process::{Child, Command},
            time::Instant,
        };
        use tokio::net::windows::named_pipe::ServerOptions;

        struct Worker(Child);
        impl Drop for Worker {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let name = format!(
            r"\\.\pipe\rabbit-render-process-probe-{}",
            std::process::id()
        );
        let server = ServerOptions::new()
            .first_pipe_instance(true)
            .reject_remote_clients(true)
            .create(&name)
            .unwrap();
        // The optional alternate executable is only for the explicit mixed-bitness
        // test invocation; both binaries must contain this same fixture.
        let exe = std::env::var_os("RABBIT_RENDER_TEST_PEER")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::env::current_exe().unwrap());
        let mut worker = Worker(
            Command::new(exe)
                .args([
                    "--exact",
                    "render::tests::async_tests::renderer_process_fixture",
                    "--ignored",
                    "--nocapture",
                ])
                .env("RABBIT_RENDER_TEST_PIPE", &name)
                .spawn()
                .unwrap(),
        );
        tokio::time::timeout(Duration::from_secs(5), server.connect())
            .await
            .unwrap()
            .unwrap();
        let (read, write) = split(server);
        let mut reader = Reader::new(read);
        let mut writer = Writer::new(write);
        let mut presenter = PresenterState::new(offer()).unwrap();
        writer
            .send(&Envelope::new(Payload::Offer(offer())), DEADLINE)
            .await
            .unwrap();
        async fn send_snapshot(
            writer: &mut Writer<
                tokio::io::WriteHalf<tokio::net::windows::named_pipe::NamedPipeServer>,
            >,
            presenter: &mut PresenterState,
            rev: u64,
        ) {
            let key = id(rev, rev);
            presenter.request(key).unwrap();
            writer
                .send(
                    &Envelope::new(Payload::Snapshot(Box::new(snapshot(key)))),
                    DEADLINE,
                )
                .await
                .unwrap();
        }
        async fn receive_ready(
            reader: &mut Reader<
                tokio::io::ReadHalf<tokio::net::windows::named_pipe::NamedPipeServer>,
            >,
        ) -> FrameReady {
            let Some(Payload::Ready(frame)) = reader.receive(DEADLINE).await.unwrap().payload
            else {
                panic!("expected frame")
            };
            frame
        }
        send_snapshot(&mut writer, &mut presenter, 1).await;
        let first = presenter.applied(receive_ready(&mut reader).await).unwrap();
        writer
            .send(&Envelope::new(Payload::Applied(first)), DEADLINE)
            .await
            .unwrap();
        send_snapshot(&mut writer, &mut presenter, 2).await;
        let second = presenter.applied(receive_ready(&mut reader).await).unwrap();
        writer
            .send(&Envelope::new(Payload::Applied(second)), DEADLINE)
            .await
            .unwrap();
        assert_eq!(presenter.retiring().collect::<Vec<_>>(), [first]);
        send_snapshot(&mut writer, &mut presenter, 3).await;
        send_snapshot(&mut writer, &mut presenter, 4).await;
        // Both buffers are occupied until first is independently retired.
        // Release the first; the latest queued snapshot must win.
        writer
            .send(
                &Envelope::new(Payload::Release(presenter.retired(first).unwrap())),
                DEADLINE,
            )
            .await
            .unwrap();
        let frame = receive_ready(&mut reader).await;
        assert_eq!(frame.lease.unwrap().id, Some(id(4, 4)));
        let newest = presenter.applied(frame).unwrap();
        assert_eq!(newest.slot, first.slot);
        writer
            .send(&Envelope::new(Payload::Applied(newest)), DEADLINE)
            .await
            .unwrap();
        writer
            .send(
                &Envelope::new(Payload::Release(presenter.retired(second).unwrap())),
                DEADLINE,
            )
            .await
            .unwrap();
        let hide = id(5, 5);
        assert_eq!(presenter.hide(hide).unwrap(), Some(newest));
        writer
            .send(&Envelope::new(Payload::Hide(hide)), DEADLINE)
            .await
            .unwrap();
        writer
            .send(
                &Envelope::new(Payload::Release(presenter.retired(newest).unwrap())),
                DEADLINE,
            )
            .await
            .unwrap();
        writer
            .send(&Envelope::new(Payload::Close(stream())), DEADLINE)
            .await
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(status) = worker.0.try_wait().unwrap() {
                assert!(status.success());
                break;
            }
            assert!(
                Instant::now() < deadline,
                "renderer process failed to close"
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        println!("presenter fixture: {}-bit process", usize::BITS);
    }
}

#[test]
fn transport_layout_and_mapping_capacity_are_checked_before_publication() {
    let key = id(1, 1);
    let lease = Lease {
        id: Some(key),
        slot: 0,
    };
    let mut frame = ready(lease);
    assert!(offer().supports_frame(&frame));
    frame.stride = 512;
    assert!(!offer().supports_frame(&frame));
    let mut mapped = offer();
    mapped.kind = TransportKind::SharedBgra as i32;
    for slot in &mut mapped.slots {
        slot.byte_capacity = 32768;
    }
    assert!(mapped.supports_frame(&frame));
    frame.stride += 4;
    assert!(!mapped.supports_frame(&frame));
    frame.stride = 0;
    assert!(!mapped.supports_frame(&frame));
    let mut presenter = PresenterState::new(mapped).unwrap();
    presenter.request(key).unwrap();
    assert_eq!(presenter.can_apply(&frame), Err(StateError::InvalidMessage));
}

#[test]
fn direct2d_negotiates_only_its_own_transports_and_declares_actual_renderer() {
    let mut connect = Connect {
        extent: None,
        stream: Some(stream()),
        transport: TransportKind::SharedBgra as i32,
        gpu: GpuApi::Auto as i32,
        byte_capacity: 256 * 1024,
        renderer: RendererKind::Direct2d as i32,
        d2d_cpu_first: false,
        allow_pull_handles: false,
    };
    assert!(connect.valid());
    roundtrip(Payload::Connect(connect));
    connect.d2d_cpu_first = true;
    assert!(connect.valid());
    roundtrip(Payload::Connect(connect));
    connect.renderer = RendererKind::Vello as i32;
    assert!(!connect.valid());
    connect.renderer = RendererKind::Direct2d as i32;
    connect.gpu = GpuApi::Dx12 as i32;
    assert!(!connect.valid());
    connect.gpu = GpuApi::Auto as i32;
    connect.transport = TransportKind::Dx12Surface as i32;
    connect.byte_capacity = 0;
    assert!(!connect.valid());
    let mut frame = ready(Lease {
        id: Some(id(1, 1)),
        slot: 0,
    });
    frame.actual_renderer = RendererKind::Direct2d as i32;
    assert!(frame.valid());
    assert!(!offer().supports_frame(&frame));
    let mut d2d_offer = offer();
    d2d_offer.kind = TransportKind::D2dSurface as i32;
    assert!(d2d_offer.supports_frame(&frame));
    roundtrip(Payload::Ready(frame.clone()));
    connect.transport = TransportKind::D2dSurface as i32;
    assert!(connect.valid());
    roundtrip(Payload::Connect(connect));
    frame.stride = frame.width * 4;
    assert!(!d2d_offer.supports_frame(&frame));
    assert!(frame.valid());
    assert!(!offer().supports_frame(&frame));
    roundtrip(Payload::Ready(frame.clone()));
    frame.actual_gpu = GpuApi::Vulkan as i32;
    assert!(!frame.valid());
}

#[test]
fn persistent_surface_negotiates_one_bounded_handle_and_no_pixel_slots() {
    let extent = SurfaceExtent {
        width: 2048,
        height: 128,
    };
    let mut connect = Connect {
        stream: Some(stream()),
        transport: TransportKind::PersistentSurface as i32,
        gpu: GpuApi::Dx12 as i32,
        renderer: RendererKind::Vello as i32,
        byte_capacity: 0,
        d2d_cpu_first: false,
        allow_pull_handles: false,
        extent: Some(extent),
    };
    assert!(connect.valid());
    roundtrip(Payload::Connect(connect));
    connect.gpu = GpuApi::Vulkan as i32;
    assert!(!connect.valid());
    connect.gpu = GpuApi::Auto as i32;
    connect.renderer = RendererKind::Direct2d as i32;
    assert!(connect.valid());
    connect.d2d_cpu_first = true;
    assert!(!connect.valid());
    connect.d2d_cpu_first = false;
    connect.extent = Some(SurfaceExtent {
        width: 8192,
        height: 8192,
    });
    assert!(!connect.valid());
    connect.extent = None;
    assert!(!connect.valid());
    let mut direct = offer();
    direct.kind = TransportKind::PersistentSurface as i32;
    direct.extent = Some(extent);
    assert!(!direct.valid());
    direct.slots.truncate(1);
    assert!(direct.valid());
    roundtrip(Payload::Offer(direct.clone()));
    let key = id(1, 1);
    let mut frame = ready(Lease {
        id: Some(key),
        slot: 0,
    });
    frame.actual_gpu = GpuApi::Dx12 as i32;
    assert!(direct.supports_frame(&frame));
    frame.actual_gpu = GpuApi::Vulkan as i32;
    assert!(!direct.supports_frame(&frame));
    frame.actual_gpu = GpuApi::Auto as i32;
    frame.actual_renderer = RendererKind::Direct2d as i32;
    assert!(direct.supports_frame(&frame));
    frame.width = 2049;
    assert!(!direct.supports_frame(&frame));
    assert!(RendererPool::new(direct.clone()).is_err());
    assert!(PresenterState::new(direct).is_err());
    roundtrip(Payload::SurfacePresented(key));
    roundtrip(Payload::SurfaceHeartbeat(stream()));
}

#[test]
fn persistent_surface_revision_and_heartbeat_state_is_validated() {
    use super::persistent::PersistentStream;
    let mut direct = offer();
    direct.kind = TransportKind::PersistentSurface as i32;
    direct.extent = Some(SurfaceExtent {
        width: 256,
        height: 128,
    });
    direct.slots.truncate(1);
    let mut state = PersistentStream::new(direct).unwrap();
    assert!(!state.heartbeat(stream()));
    let first = id(1, 1);
    let second = id(2, 2);
    assert_eq!(state.request(&snapshot(first)), Ok(first));
    assert!(state.heartbeat(stream()));
    assert_eq!(
        state.request(&snapshot(second)),
        Err(StateError::WrongSlotState)
    );
    let frame = |id| FrameReady {
        actual_gpu: GpuApi::Dx12 as i32,
        ..ready(Lease {
            id: Some(id),
            slot: 0,
        })
    };
    assert_eq!(
        state.complete(&frame(second)),
        Err(StateError::WrongSlotState)
    );
    assert_eq!(state.complete(&frame(first)), Ok(()));
    assert_eq!(state.presented(first), Ok(true));
    assert_eq!(state.request(&snapshot(second)), Ok(second));
    assert_eq!(state.complete(&frame(second)), Ok(()));
    assert_eq!(state.presented(first), Ok(false));
    assert_eq!(state.presented(second), Ok(true));
    assert_eq!(state.presented(id(3, 3)), Err(StateError::StaleRevision));
    let other = StreamId {
        connection_epoch: 10,
        ..stream()
    };
    assert!(!state.heartbeat(other));
    assert_eq!(
        state.presented(FrameId {
            stream: Some(other),
            ..second
        }),
        Err(StateError::WrongStream)
    );
}

#[test]
fn negotiated_source_handles_reject_mixed_ambiguous_and_duplicate_offers() {
    let mut source = offer();
    for slot in &mut source.slots {
        slot.source_handle = std::mem::take(&mut slot.recipient_handle);
    }
    assert!(source.uses_source_handles());
    assert!(source.valid());
    roundtrip(Payload::Offer(source.clone()));
    roundtrip(Payload::Connect(Connect {
        extent: None,
        stream: Some(stream()),
        transport: TransportKind::Dx12Surface as i32,
        gpu: GpuApi::Dx12 as i32,
        byte_capacity: 0,
        renderer: RendererKind::Vello as i32,
        d2d_cpu_first: false,
        allow_pull_handles: true,
    }));
    roundtrip(Payload::HandlesAcquired(stream()));
    roundtrip(Payload::HandlesConfirmed(stream()));
    let mut mixed = source.clone();
    mixed.slots[1].recipient_handle = std::mem::take(&mut mixed.slots[1].source_handle);
    assert!(!mixed.valid());
    let mut ambiguous = source.clone();
    ambiguous.slots[0].recipient_handle = 0x1000;
    assert!(!ambiguous.valid());
    source.slots[1].source_handle = source.slots[0].source_handle;
    assert!(!source.valid());
}

#[test]
fn renderer_window_requires_value_only_handshake() {
    let mut request = Connect {
        stream: Some(stream()),
        transport: TransportKind::RendererWindow as i32,
        gpu: GpuApi::Auto as i32,
        renderer: RendererKind::Direct2d as i32,
        ..Default::default()
    };
    assert!(request.valid());
    request.allow_pull_handles = true;
    assert!(!request.valid());
    request.allow_pull_handles = false;
    request.byte_capacity = 4;
    assert!(!request.valid());
    request.byte_capacity = 0;
    request.gpu = GpuApi::Vulkan as i32;
    assert!(!request.valid());
    request.renderer = RendererKind::Vello as i32;
    assert!(request.valid());
}
