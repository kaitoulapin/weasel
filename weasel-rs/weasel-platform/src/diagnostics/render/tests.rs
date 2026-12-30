use super::producer::{direct2d, failed, presented, request, start, vello_failed};
use super::{DrawingDevice, RenderStatus, RenderStatusKind, decode, read, state_path};
use std::{
    thread,
    time::{Duration, Instant},
};

fn await_kind(directory: &std::path::Path, session: u32, kind: RenderStatusKind) -> RenderStatus {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if let Some(status) = read(directory, session).unwrap()
            && status.kind == kind
        {
            return status;
        }
        assert!(Instant::now() < deadline, "missing diagnostic {kind:?}");
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn independent_role_snapshots_select_latest_and_reject_dead_state() {
    let root = tempfile::tempdir().unwrap();
    let session = std::process::id().wrapping_add(600_000);
    let server_token = format!("{}-101", std::process::id());
    let renderer_token = format!("{}-102", std::process::id());
    let server = super::NamedMutex::try_create(&super::marker_name(session, &server_token))
        .unwrap()
        .unwrap();
    let renderer = super::NamedMutex::try_create(&super::marker_name(session, &renderer_token))
        .unwrap()
        .unwrap();
    let s = state_path(root.path(), session, false);
    let r = state_path(root.path(), session, true);
    std::fs::create_dir_all(s.parent().unwrap()).unwrap();
    std::fs::write(&s, format!("v1\t{server_token}\t20\td2d\tserver\n")).unwrap();
    std::fs::write(
        &r,
        format!("v2-renderer\t{renderer_token}\t30\td2d-independent\tremote\n"),
    )
    .unwrap();
    assert_eq!(
        read(root.path(), session).unwrap().unwrap().kind,
        RenderStatusKind::Direct2dIndependent
    );
    std::fs::write(
        &s,
        format!("v1\t{server_token}\t40\td2d-fallback\tserver\n"),
    )
    .unwrap();
    let state = read(root.path(), session).unwrap().unwrap();
    assert_eq!(state.kind, RenderStatusKind::Direct2dFallback);
    assert!(state.process_priority.is_some());
    drop(renderer);
    assert!(
        read(root.path(), session)
            .unwrap()
            .unwrap()
            .process_priority
            .is_none()
    );
    drop(server);
    assert!(read(root.path(), session).unwrap().is_none());
}

#[test]
fn reads_old_records_and_new_device_prefix() {
    let (_, _, old) =
        decode("v2-renderer\t42-1\t10\td2d-independent-composition\tRenderer-owned HWND").unwrap();
    assert_eq!(old.drawing_device, None);
    for device in [
        DrawingDevice::Warp,
        DrawingDevice::Hardware,
        DrawingDevice::Software,
    ] {
        let record = format!(
            "v2-renderer\t42-1\t10\td2d-independent-composition\tdrawing_device={}; Renderer-owned HWND",
            device.as_str()
        );
        let (_, _, status) = decode(&record).unwrap();
        assert_eq!(status.drawing_device, Some(device));
        assert_eq!(status.detail, old.detail);
    }
}

#[test]
fn tracks_presented_frames_fallback_recovery_and_server_lifetime() {
    let root = tempfile::tempdir().unwrap();
    let session = 42;
    assert_eq!(read(root.path(), session).unwrap(), None);
    let guard = start(root.path(), session).unwrap();
    assert_eq!(
        await_kind(root.path(), session, RenderStatusKind::Pending).process_priority,
        None
    );
    request(false, "auto");
    direct2d(Some(DrawingDevice::Warp));
    assert_eq!(
        await_kind(root.path(), session, RenderStatusKind::Direct2d).drawing_device,
        Some(DrawingDevice::Warp)
    );
    request(true, "vulkan");
    await_kind(root.path(), session, RenderStatusKind::Pending);
    presented(
        RenderStatusKind::VelloVulkanReadback,
        Some(DrawingDevice::Hardware),
        "",
    );
    await_kind(root.path(), session, RenderStatusKind::VelloVulkanReadback);
    request(true, "dx12");
    vello_failed("adapter unavailable");
    direct2d(Some(DrawingDevice::Warp));
    let status = await_kind(root.path(), session, RenderStatusKind::Direct2dFallback);
    assert_eq!(status.detail, "adapter unavailable");
    assert_eq!(status.drawing_device, Some(DrawingDevice::Warp));
    let log = state_path(root.path(), session, false);
    let len = std::fs::metadata(&log).unwrap().len();
    for _ in 0..100 {
        direct2d(Some(DrawingDevice::Warp));
    }
    thread::sleep(Duration::from_millis(30));
    assert_eq!(std::fs::metadata(&log).unwrap().len(), len);
    request(true, "dx12");
    await_kind(root.path(), session, RenderStatusKind::Pending);
    presented(
        RenderStatusKind::VelloDx12Composition,
        Some(DrawingDevice::Hardware),
        "",
    );
    await_kind(root.path(), session, RenderStatusKind::VelloDx12Composition);
    presented(
        RenderStatusKind::VelloDx12Readback,
        Some(DrawingDevice::Software),
        "composition failed",
    );
    await_kind(root.path(), session, RenderStatusKind::VelloDx12Readback);
    for n in 0..500 {
        failed(&format!("present failed {n}"));
    }
    failed("present failed");
    await_kind(root.path(), session, RenderStatusKind::Failed);
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if read(root.path(), session)
            .unwrap()
            .is_some_and(|status| status.detail == "present failed")
        {
            break;
        }
        assert!(Instant::now() < deadline, "latest state was not published");
        thread::sleep(Duration::from_millis(10));
    }
    assert!(!super::journal(root.path(), session).exists());
    assert!(std::fs::metadata(&log).unwrap().len() <= super::RECORD_LIMIT);
    assert_eq!(std::fs::read_dir(log.parent().unwrap()).unwrap().count(), 1);
    drop(guard);
    assert_eq!(read(root.path(), session).unwrap(), None);
}
