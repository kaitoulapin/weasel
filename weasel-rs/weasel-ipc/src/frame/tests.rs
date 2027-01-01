use super::*;

#[test]
fn all_command_ids_match_the_native_contract() {
    let commands = [
        Command::Echo,
        Command::StartSession,
        Command::EndSession,
        Command::ProcessKeyEvent,
        Command::ShutdownServer,
        Command::FocusIn,
        Command::FocusOut,
        Command::UpdateInputPosition,
        Command::StartMaintenance,
        Command::EndMaintenance,
        Command::CommitComposition,
        Command::ClearComposition,
        Command::TrayCommand,
        Command::SelectCandidate,
        Command::HighlightCandidate,
        Command::ChangePage,
        Command::ReloadRenderPreferences,
    ];
    for (command, raw) in commands.into_iter().zip(0x8001..=0x8011) {
        assert_eq!(command as u32, raw);
        let encoded = RequestHeader::new(command, 0, 0).encode();
        assert_eq!(encoded[..4], raw.to_le_bytes());
        assert_eq!(RequestHeader::decode(encoded).command(), Some(command));
    }
    let reload = RequestHeader::new(Command::ReloadFrontendConfig, 0, 0);
    assert_eq!(reload.command_id, 0x8100);
    assert_eq!(
        RequestHeader::decode(reload.encode()).command(),
        Some(Command::ReloadFrontendConfig)
    );
    for raw in [0, 0x8000, 0x8012, u32::MAX] {
        let header = RequestHeader {
            command_id: raw,
            parameter: 0,
            session_id: 7,
        };
        assert_eq!(header.command(), None);
        assert_eq!(RequestHeader::decode(header.encode()), header);
    }
}

#[test]
fn exact_native_request_and_reply_bytes() {
    // Same golden values as the C++ oracle in test-engine/pipe_protocol_test.cc.
    let header = RequestHeader::new(Command::StartSession, 0x12345678, 0x90abcdef);
    let golden = [
        0x02, 0x80, 0, 0, 0x78, 0x56, 0x34, 0x12, 0xef, 0xcd, 0xab, 0x90, 0x19, 0x50, 0x3d, 0xd8,
        0x00, 0xde, 0x0a, 0,
    ];
    let body = [0x5019, 0xd83d, 0xde00, 10];
    let mut output = Vec::new();
    RequestFrame::encode_into(header, &body, &mut output).unwrap();
    assert_eq!(output, golden);
    let request = RequestFrame::decode(&golden).unwrap();
    assert_eq!(request.header, header);
    assert_eq!(request.body.units().collect::<Vec<_>>(), body);

    let golden_reply = [
        0x78, 0x56, 0x34, 0x12, 0x19, 0x50, 0x3d, 0xd8, 0, 0xde, 10, 0,
    ];
    ReplyFrame::encode_into(ReplyHeader(0x12345678), &body, &mut output).unwrap();
    assert_eq!(output, golden_reply);
    let reply = ReplyFrame::decode(&golden_reply).unwrap();
    assert_eq!(reply.header, ReplyHeader(0x12345678));
    assert_eq!(reply.body.units().collect::<Vec<_>>(), body);
}

#[test]
fn preserves_raw_units_and_reuses_storage_without_stale_body() {
    let header = RequestHeader::new(Command::Echo, 1, 2);
    let body = [0, 0xd800, 0xdfff, 0xffff];
    let mut output = Vec::with_capacity(128);
    let address = output.as_ptr();
    RequestFrame::encode_into(header, &body, &mut output).unwrap();
    assert_eq!(output.as_ptr(), address);
    assert_eq!(
        RequestFrame::decode(&output)
            .unwrap()
            .body
            .units()
            .collect::<Vec<_>>(),
        body
    );
    RequestFrame::encode_into(header, &[], &mut output).unwrap();
    assert_eq!(output, header.encode());
    assert_eq!(RequestFrame::decode(&output).unwrap().body.units().len(), 0);
    ReplyFrame::encode_into(ReplyHeader(0), &[], &mut output).unwrap();
    assert_eq!(output, [0; 4]);
    assert_eq!(ReplyFrame::decode(&output).unwrap().body.units().len(), 0);
}

#[test]
fn rejects_truncated_headers_and_partial_utf16_units() {
    for size in 0..REQUEST_HEADER_BYTES {
        assert_eq!(
            RequestFrame::decode(&vec![0; size]),
            Err(FrameError::ShortHeader)
        );
    }
    for size in 0..REPLY_HEADER_BYTES {
        assert_eq!(
            ReplyFrame::decode(&vec![0; size]),
            Err(FrameError::ShortHeader)
        );
    }
    assert_eq!(
        RequestFrame::decode(&[0; REQUEST_HEADER_BYTES + 1]),
        Err(FrameError::OddBodyLength)
    );
    assert_eq!(
        ReplyFrame::decode(&[0; REPLY_HEADER_BYTES + 1]),
        Err(FrameError::OddBodyLength)
    );
}

#[test]
fn bounds_match_legacy_channel_and_failed_encoding_is_atomic() {
    let header = RequestHeader::new(Command::StartSession, 0, 0);
    let units = vec![0x1234; (MAX_FRAME_BYTES - REQUEST_HEADER_BYTES) / 2 + 1];
    let mut output = vec![42];
    assert_eq!(
        RequestFrame::encode_into(header, &units, &mut output),
        Err(FrameError::BodyTooLarge)
    );
    assert_eq!(output, [42]);
    RequestFrame::encode_into(header, &units[..units.len() - 1], &mut output).unwrap();
    assert_eq!(output.len(), MAX_FRAME_BYTES);

    let units = vec![0x1234; (MAX_FRAME_BYTES - REPLY_HEADER_BYTES) / 2 + 1];
    let mut output = vec![42];
    assert_eq!(
        ReplyFrame::encode_into(ReplyHeader(0), &units, &mut output),
        Err(FrameError::BodyTooLarge)
    );
    assert_eq!(output, [42]);
    ReplyFrame::encode_into(ReplyHeader(0), &units[..units.len() - 1], &mut output).unwrap();
    assert_eq!(output.len(), MAX_FRAME_BYTES);

    // The old reader can accept a complete extra buffer after the header.
    let mut request = vec![0; REQUEST_HEADER_BYTES + MAX_BODY_BYTES];
    assert_eq!(
        RequestFrame::decode(&request).unwrap().body.units().len(),
        MAX_BODY_BYTES / 2
    );
    request.extend([0, 0]);
    assert_eq!(
        RequestFrame::decode(&request),
        Err(FrameError::BodyTooLarge)
    );
    let mut reply = vec![0; REPLY_HEADER_BYTES + MAX_BODY_BYTES];
    assert_eq!(
        ReplyFrame::decode(&reply).unwrap().body.units().len(),
        MAX_BODY_BYTES / 2
    );
    reply.extend([0, 0]);
    assert_eq!(ReplyFrame::decode(&reply), Err(FrameError::BodyTooLarge));
}
