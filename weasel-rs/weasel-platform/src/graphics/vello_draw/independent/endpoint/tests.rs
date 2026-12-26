use super::*;
use weasel_ipc::render::wire::{RendererKind, StreamId};
use windows_sys::Win32::System::Memory::{FILE_MAP_WRITE, MapViewOfFile, UnmapViewOfFile};

#[test]
fn pull_offer_exports_only_read_rights_and_rejects_wrong_acknowledgement() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let (peer, _) = open_peer_process(std::process::id()).unwrap();
        let stream = StreamId {
            session: 1,
            connection_epoch: 1,
            context_generation: 1,
            window_generation: 1,
            surface_generation: 1,
        };
        let connect = Connect {
            stream: Some(stream),
            transport: TransportKind::SharedBgra as i32,
            gpu: GpuApi::Auto as i32,
            byte_capacity: 4096,
            renderer: RendererKind::Direct2d as i32,
            d2d_cpu_first: true,
            extent: None,
            allow_pull_handles: true,
        };
        let resources = [resource(&connect).unwrap(), resource(&connect).unwrap()];
        let mut transfer = Transfer::new(&peer, false, 2);
        let offer = SurfaceOffer {
            stream: Some(stream),
            kind: connect.transport,
            extent: None,
            slots: resources
                .iter()
                .enumerate()
                .map(|(i, resource)| {
                    transfer
                        .slot(i as u32, resource, FILE_MAP_READ, 4096)
                        .unwrap()
                })
                .collect(),
        };
        let (server, client) = tokio::io::duplex(4096);
        let server = async move {
            let (read, write) = split(server);
            transfer
                .deliver(&mut Reader::new(read), &mut Writer::new(write), offer)
                .await
        };
        let client = async move {
            let (read, write) = split(client);
            let mut reader = Reader::new(read);
            let mut writer = Writer::new(write);
            let Some(Payload::Offer(offer)) = reader.receive(HANDSHAKE).await.unwrap().payload
            else {
                panic!("expected source handle offer");
            };
            assert!(offer.uses_source_handles());
            for slot in offer.slots {
                assert_eq!(slot.recipient_handle, 0);
                let raw = usize::try_from(slot.source_handle).unwrap() as HANDLE;
                // SAFETY: same-process fixture export is still held by the server
                // awaiting acknowledgement. Map only the advertised extent.
                let write_view = unsafe { MapViewOfFile(raw, FILE_MAP_WRITE, 0, 0, 4096) };
                if !write_view.Value.is_null() {
                    // SAFETY: an unexpected successful mapping must be released.
                    unsafe { UnmapViewOfFile(write_view) };
                    panic!("export granted writable access");
                }
                // SAFETY: same live export, read-only view of the advertised slot.
                let read_view = unsafe { MapViewOfFile(raw, FILE_MAP_READ, 0, 0, 4096) };
                assert!(!read_view.Value.is_null());
                // SAFETY: this exact successful view is independently owned.
                unsafe { UnmapViewOfFile(read_view) };
            }
            let wrong = StreamId {
                connection_epoch: 2,
                ..stream
            };
            writer
                .send(&Envelope::new(Payload::HandlesAcquired(wrong)), HANDSHAKE)
                .await
                .unwrap();
            assert!(reader.receive(HANDSHAKE).await.is_err());
        };
        let (result, ()) = tokio::join!(server, client);
        assert_eq!(result.unwrap_err(), "missing source handle acknowledgement");
    });
}
