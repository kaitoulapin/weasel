//! Real candidate-scene counterpart to the geometry-only surface proof.
use super::*;
use crate::graphics::independent::serve;
use tokio::{
    io::split,
    net::windows::named_pipe::{ClientOptions, ServerOptions},
};
use weasel_ipc::render::{
    slots::PresenterState,
    transport::{Reader, Writer},
    wire::{
        self, Content, Envelope, FrameId, Payload, RenderSnapshot, SlotOffer, Status, StreamId,
        StyleSnapshot, SurfaceOffer, Text, TransportKind,
    },
};
use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_READ, MapViewOfFile, PAGE_READWRITE, UnmapViewOfFile,
};
#[cfg(feature = "independent-presenter")]
mod anchor;
#[cfg(feature = "independent-presenter")]
mod contention;
#[cfg(all(
    feature = "independent-renderer",
    feature = "independent-presenter",
    feature = "vello-gpu"
))]
mod owned;

const CHILD: &str = "graphics::remote::tests::candidate::candidate_worker_child";

fn stream() -> StreamId {
    StreamId {
        session: 1,
        connection_epoch: 1,
        context_generation: 1,
        window_generation: 1,
        surface_generation: 1,
    }
}
fn id(n: u64) -> FrameId {
    FrameId {
        stream: Some(stream()),
        revision: n,
        input_revision: n,
    }
}
fn units(s: &str) -> Vec<u8> {
    wire::utf16le(&s.encode_utf16().collect::<Vec<_>>())
}
fn text(s: &str) -> Text {
    Text {
        units: units(s),
        attributes: vec![],
    }
}
fn snapshot(n: u64, layout: i32, dpi: u32) -> RenderSnapshot {
    let font = units("Microsoft YaHei UI, Segoe UI Emoji, Segoe UI");
    RenderSnapshot {
        id: Some(id(n)),
        dpi,
        anchor: Some(wire::Rect {
            left: 40,
            top: 30,
            right: 42,
            bottom: 40,
        }),
        work_area: Some(wire::Rect {
            left: 0,
            top: 0,
            right: 1600,
            bottom: 1000,
        }),
        content: Some(Content {
            preedit: Some(text("shu ru fa")),
            candidates: ["输入法", "候选", "📚"].into_iter().map(text).collect(),
            labels: ["1", "2", "3"].into_iter().map(text).collect(),
            comments: ["", "拼音", "书"].into_iter().map(text).collect(),
            highlighted: 0,
            last_page: true,
            ..Default::default()
        }),
        status: Some(Status {
            composing: true,
            ..Default::default()
        }),
        style: Some(StyleSnapshot {
            font_face: font.clone(),
            label_font_face: font.clone(),
            comment_font_face: font,
            label_text_format: units("%s."),
            font_point: 15,
            label_font_point: 12,
            comment_font_point: 10,
            layout_type: layout,
            inline_preedit: false,
            vertical_text_left_to_right: true,
            margin_x: 10,
            margin_y: 8,
            spacing: 8,
            candidate_spacing: 8,
            hilite_spacing: 4,
            hilite_padding_x: 5,
            hilite_padding_y: 4,
            round_corner: 4,
            round_corner_ex: 8,
            back_color: 0xc0ffffff,
            text_color: 0xff000000,
            candidate_text_color: 0xff000000,
            label_text_color: 0xff000000,
            comment_text_color: 0xff000000,
            hilited_candidate_back_color: 0xff00ff00,
            hilited_candidate_text_color: 0xff000000,
            hilited_label_text_color: 0xff000000,
            hilited_comment_text_color: 0xff000000,
            ..Default::default()
        }),
        ..Default::default()
    }
}
#[test]
#[ignore = "spawned only by the trusted test parent"]
fn candidate_worker_child() {
    let Ok(name) = std::env::var("WEASEL_REAL_RENDER_TEST_PIPE") else {
        return;
    };
    let backend = if std::env::var("WEASEL_REAL_RENDER_TEST_GPU").as_deref() == Ok("vulkan") {
        VelloGpuBackend::Vulkan
    } else {
        VelloGpuBackend::Dx12
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let client = ClientOptions::new().open(&name).unwrap();
        let (r, w) = split(client);
        let mut reader = Reader::new(r);
        let writer = Writer::new(w);
        let Some(Payload::Offer(offer)) = reader.receive(TIMEOUT).await.unwrap().payload else {
            panic!("expected test offer")
        };
        assert!(offer.valid());
        let handles = std::array::from_fn(|i| {
            let raw = usize::try_from(offer.slots[i].recipient_handle).unwrap();
            // SAFETY: the known parent fixture duplicated exactly these real
            // kernel resource handles into this child before sending the offer.
            unsafe { OwnedHandle::from_raw_handle(raw as _) }
        });
        // SAFETY: both verified handles were duplicated by the trusted test parent.
        unsafe {
            serve(
                reader,
                writer,
                offer,
                handles,
                crate::graphics::independent::RendererBackend::Vello(backend),
            )
            .await
        }
        .unwrap();
    });
}
fn new_mapping(capacity: u32) -> OwnedHandle {
    // SAFETY: create a private page-file-backed mapping with no inherited handle.
    let raw = unsafe {
        CreateFileMappingW(
            INVALID_HANDLE_VALUE,
            std::ptr::null(),
            PAGE_READWRITE,
            0,
            capacity,
            std::ptr::null(),
        )
    };
    assert!(!raw.is_null());
    // SAFETY: successful native call returned one owned handle.
    unsafe { OwnedHandle::from_raw_handle(raw) }
}
fn new_surface() -> OwnedHandle {
    // SAFETY: create a new composition surface with private ownership.
    let raw = unsafe {
        DCompositionCreateSurfaceHandle(
            (COMPOSITIONOBJECT_READ | COMPOSITIONOBJECT_WRITE) as u32,
            None,
        )
    }
    .unwrap();
    // SAFETY: successful native call returned an owned handle.
    unsafe { OwnedHandle::from_raw_handle(raw.0) }
}
fn duplicate(worker: &Worker, handle: &OwnedHandle) -> u64 {
    let mut raw = std::ptr::null_mut();
    // SAFETY: duplicate an owned handle into our live child process.
    let duplicated = unsafe {
        DuplicateHandle(
            GetCurrentProcess(),
            handle.as_raw_handle(),
            worker.0.as_raw_handle(),
            &mut raw,
            0,
            0,
            DUPLICATE_SAME_ACCESS,
        )
    };
    assert_ne!(duplicated, 0);
    raw as usize as u64
}
struct DesktopScope(DPI_AWARENESS_CONTEXT);
impl Drop for DesktopScope {
    fn drop(&mut self) {
        // SAFETY: restore the previous thread DPI context.
        unsafe { SetThreadDpiAwarenessContext(self.0) };
    }
}
fn desktop_contains_green_and_dark(frame: &wire::FrameReady) -> bool {
    let Some(r) = frame.candidate_hits.first() else {
        return false;
    };
    let mut green = false;
    let mut dark = false;
    for y in (r.top.max(0)..r.bottom).step_by(3) {
        for x in (r.left.max(0)..r.right).step_by(3) {
            let c = pixel(40 + x, 40 + y);
            green |= similar(c, 0x00ff00);
            dark |= similar(c, 0x000000);
            if green && dark {
                return true;
            }
        }
    }
    false
}
fn mapped_pixels(handle: &OwnedHandle, frame: &wire::FrameReady) {
    let n = (frame.stride * frame.height) as usize;
    // SAFETY: read only the published immutable slot, within verified extent.
    let view = unsafe { MapViewOfFile(handle.as_raw_handle(), FILE_MAP_READ, 0, 0, n) };
    assert!(!view.Value.is_null());
    // SAFETY: mapping is live and worker will not reuse it before release.
    let pixels = unsafe { std::slice::from_raw_parts(view.Value.cast::<u8>(), n) };
    assert!(
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3])
    );
    assert!(pixels.as_chunks::<4>().0.contains(&[0, 255, 0, 255]));
    assert!(pixels.as_chunks::<4>().0.contains(&[0, 0, 0, 255]));
    assert!(
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[3] > 0 && p[3] < 255)
    );
    // SAFETY: no borrowed pixels are used after unmapping.
    unsafe { UnmapViewOfFile(view) };
}
#[test]
#[ignore = "interactive GPU test; real separate renderer process and candidate scenes"]
fn actual_independent_candidate_worker() {
    let _sta = crate::process::Sta::new().unwrap();
    // SAFETY: test window uses physical coordinates; restore on exit.
    let previous =
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    assert!(!previous.is_null());
    let _dpi = DesktopScope(previous);
    let base = create_window(WS_EX_TOPMOST | WS_EX_NOACTIVATE, 6, 640, 500);
    let host = create_window(
        WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP,
        0,
        640,
        500,
    );
    // SAFETY: show only the test-owned background without activating it.
    unsafe {
        ShowWindow(base.0, SW_SHOWNOACTIVATE);
    }
    until(|| similar(pixel(42, 42), 0xffffff), "white background");
    // SAFETY: the test window and DirectComposition tree are owned by this STA.
    let (composition, target, visual) = unsafe {
        let composition: IDCompositionDevice =
            DCompositionCreateDevice(None::<&IDXGIDevice>).unwrap();
        let target = composition.CreateTargetForHwnd(HWND(host.0), true).unwrap();
        let visual = composition.CreateVisual().unwrap();
        target.SetRoot(&visual).unwrap();
        composition.Commit().unwrap();
        (composition, target, visual)
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    for (index, kind) in [TransportKind::Dx12Surface, TransportKind::SharedBgra]
        .into_iter()
        .enumerate()
    {
        let capacity = 4 * 1024 * 1024;
        let handles = [
            if index == 0 {
                new_surface()
            } else {
                new_mapping(capacity)
            },
            if index == 0 {
                new_surface()
            } else {
                new_mapping(capacity)
            },
        ];
        let name = format!(
            r"\\.\pipe\rabbit-real-candidate-{}-{index}",
            std::process::id()
        );
        runtime.block_on(async {
            let server = ServerOptions::new()
                .first_pipe_instance(true)
                .reject_remote_clients(true)
                .create(&name)
                .unwrap();
            let mut worker = Worker(
                Command::new(std::env::current_exe().unwrap())
                    .args(["--exact", CHILD, "--ignored", "--nocapture"])
                    .env("WEASEL_REAL_RENDER_TEST_PIPE", &name)
                    .env(
                        "WEASEL_REAL_RENDER_TEST_GPU",
                        if index == 0 { "dx12" } else { "vulkan" },
                    )
                    .spawn()
                    .unwrap(),
            );
            tokio::time::timeout(TIMEOUT, server.connect())
                .await
                .unwrap()
                .unwrap();
            let offer = SurfaceOffer {
                extent: None,
                stream: Some(stream()),
                kind: kind as i32,
                slots: handles
                    .iter()
                    .enumerate()
                    .map(|(i, h)| SlotOffer {
                        slot: i as u32,
                        recipient_handle: duplicate(&worker, h),
                        source_handle: 0,
                        byte_capacity: if index == 0 { 0 } else { u64::from(capacity) },
                    })
                    .collect(),
            };
            let mut state = PresenterState::new(offer.clone()).unwrap();
            let (r, w) = split(server);
            let mut reader = Reader::new(r);
            let mut writer = Writer::new(w);
            writer
                .send(&Envelope::new(Payload::Offer(offer)), TIMEOUT)
                .await
                .unwrap();
            for (n, layout, dpi) in [(1, 1, 96), (2, 0, 144)] {
                state.request(id(n)).unwrap();
                writer
                    .send(
                        &Envelope::new(Payload::Snapshot(Box::new(snapshot(n, layout, dpi)))),
                        TIMEOUT,
                    )
                    .await
                    .unwrap();
                let Some(Payload::Ready(frame)) = reader.receive(TIMEOUT).await.unwrap().payload
                else {
                    panic!("expected actual rendered frame")
                };
                assert_eq!(frame.candidate_hits.len(), 3);
                assert!(state.can_apply(&frame).unwrap());
                let slot = frame.lease.unwrap().slot as usize;
                if index == 0 {
                    // SAFETY: only the test owns these composition handles and the host HWND.
                    unsafe {
                        let surface = composition
                            .CreateSurfaceFromHandle(HANDLE(handles[slot].as_raw_handle()))
                            .unwrap();
                        visual.SetContent(&surface).unwrap();
                        composition.Commit().unwrap();
                        SetWindowPos(
                            host.0,
                            std::ptr::null_mut(),
                            0,
                            0,
                            frame.width as i32,
                            frame.height as i32,
                            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                        ShowWindow(host.0, SW_SHOWNOACTIVATE);
                    }
                    until(
                        || desktop_contains_green_and_dark(&frame),
                        "actual candidate glyphs and highlight pixels",
                    );
                    assert_eq!(frame.stride, 0);
                } else {
                    mapped_pixels(&handles[slot], &frame);
                }
                println!(
                    "{kind:?}: layout {layout}, dpi {dpi}, {}x{}, {} hits",
                    frame.width,
                    frame.height,
                    frame.candidate_hits.len()
                );
                let lease = state.applied(frame).unwrap();
                writer
                    .send(&Envelope::new(Payload::Applied(lease)), TIMEOUT)
                    .await
                    .unwrap();
                // Two frames, no slot reuse until the native retirement
                // proof is established. Close the whole generation below.
            }
            if index == 0 {
                // SAFETY: detach the visual before closing the rendering generation.
                unsafe {
                    visual.SetContent(None::<&windows::core::IUnknown>).unwrap();
                    composition.Commit().unwrap();
                    ShowWindow(host.0, SW_HIDE);
                }
            }
            writer
                .send(&Envelope::new(Payload::Close(stream())), TIMEOUT)
                .await
                .unwrap();
            until(|| worker.0.try_wait().unwrap().is_some(), "worker exit");
            assert!(worker.0.wait().unwrap().success());
        });
    }
    drop(target);
}

#[test]
#[ignore = "launches freshly built renderer executable, requires interactive desktop"]
fn actual_renderer_binary_bootstrap() {
    use crate::graphics::independent::endpoint_name;
    use weasel_ipc::render::wire::{Connect, GpuApi};
    use windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId;
    let binary = std::env::var_os("WEASEL_RENDERER_TEST_EXE").expect("set path to staged renderer");
    let diagnostic_root = tempfile::tempdir().unwrap();
    let nonce = u64::from(std::process::id());
    let worker = Worker(
        Command::new(binary)
            .arg("--fixture")
            .arg(nonce.to_string())
            .env("TEMP", diagnostic_root.path())
            .spawn()
            .unwrap(),
    );
    let name = format!("{}-fixture-{nonce}", endpoint_name().unwrap());
    let _sta = crate::process::Sta::new().unwrap();
    // SAFETY: test window and samples use physical screen coordinates.
    let previous =
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    assert!(!previous.is_null());
    let _dpi = DesktopScope(previous);
    let base = create_window(WS_EX_TOPMOST | WS_EX_NOACTIVATE, 6, 640, 500);
    let host = create_window(
        WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP,
        0,
        640,
        500,
    );
    // SAFETY: test-owned window, no application activation.
    unsafe {
        ShowWindow(base.0, SW_SHOWNOACTIVATE);
    }
    until(|| similar(pixel(42, 42), 0xffffff), "white reference");
    // SAFETY: this STA owns the candidate test window and visual.
    let (composition, target, visual) = unsafe {
        let composition: IDCompositionDevice =
            DCompositionCreateDevice(None::<&IDXGIDevice>).unwrap();
        let target = composition.CreateTargetForHwnd(HWND(host.0), true).unwrap();
        let visual = composition.CreateVisual().unwrap();
        target.SetRoot(&visual).unwrap();
        composition.Commit().unwrap();
        (composition, target, visual)
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let only_d2d = std::env::var("WEASEL_TEST_COMPOSITION_KIND").as_deref() == Ok("d2d");
    for (kind, gpu, backend) in [
        (
            TransportKind::D2dSurface,
            GpuApi::Auto,
            wire::RendererKind::Direct2d,
        ),
        (
            TransportKind::Dx12Surface,
            GpuApi::Dx12,
            wire::RendererKind::Vello,
        ),
        (
            TransportKind::SharedBgra,
            GpuApi::Vulkan,
            wire::RendererKind::Vello,
        ),
    ] {
        if only_d2d && kind != TransportKind::D2dSurface {
            continue;
        }
        runtime.block_on(async {
            let deadline = Instant::now() + TIMEOUT;
            let client = loop {
                match ClientOptions::new().open(&name) {
                    Ok(client) => break client,
                    Err(error) => {
                        assert!(
                            Instant::now() < deadline,
                            "renderer endpoint unavailable: {error}"
                        );
                        tokio::time::sleep(Duration::from_millis(20)).await;
                    }
                }
            };
            let mut pid = 0;
            // SAFETY: live client handle and writable output; authenticate the
            // launched test binary by actual kernel process identity.
            let verified = unsafe { GetNamedPipeServerProcessId(client.as_raw_handle(), &mut pid) };
            assert_ne!(verified, 0);
            assert_eq!(pid, worker.0.id(), "must not connect to unrelated renderer");
            let (r, w) = split(client);
            let mut reader = Reader::new(r);
            let mut writer = Writer::new(w);
            writer
                .send(
                    &Envelope::new(Payload::Connect(Connect {
                        extent: None,
                        stream: Some(stream()),
                        transport: kind as i32,
                        gpu: gpu as i32,
                        renderer: backend as i32,
                        d2d_cpu_first: false,
                        allow_pull_handles: false,
                        byte_capacity: if kind == TransportKind::SharedBgra {
                            4 * 1024 * 1024
                        } else {
                            0
                        },
                    })),
                    TIMEOUT,
                )
                .await
                .unwrap();
            let Some(Payload::Offer(offer)) = reader.receive(TIMEOUT).await.unwrap().payload else {
                panic!("missing renderer-owned offer")
            };
            let handles: [OwnedHandle; 2] = std::array::from_fn(|i| {
                let raw = usize::try_from(offer.slots[i].recipient_handle).unwrap();
                // SAFETY: the verified renderer process created and duplicated the
                // read-only handles into this test process before offering them.
                unsafe { OwnedHandle::from_raw_handle(raw as _) }
            });
            let mut state = PresenterState::new(offer).unwrap();
            state.request(id(1)).unwrap();
            let first_started = Instant::now();
            writer
                .send(
                    &Envelope::new(Payload::Snapshot(Box::new(snapshot(1, 1, 96)))),
                    TIMEOUT,
                )
                .await
                .unwrap();
            let Some(Payload::Ready(frame)) = reader.receive(TIMEOUT).await.unwrap().payload else {
                panic!("missing frame")
            };
            let first_ready = first_started.elapsed();
            assert!(state.can_apply(&frame).unwrap());
            assert_eq!(frame.actual_renderer, backend as i32);
            let slot = frame.lease.unwrap().slot as usize;
            if kind != TransportKind::SharedBgra {
                // SAFETY: this is the actual read-only composition surface issued
                // by the renderer; the test owns its window and visual.
                unsafe {
                    let surface = composition
                        .CreateSurfaceFromHandle(HANDLE(handles[slot].as_raw_handle()))
                        .unwrap();
                    visual.SetContent(&surface).unwrap();
                    composition.Commit().unwrap();
                    SetWindowPos(
                        host.0,
                        std::ptr::null_mut(),
                        0,
                        0,
                        frame.width as i32,
                        frame.height as i32,
                        SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                    ShowWindow(host.0, SW_SHOWNOACTIVATE);
                }
                until(
                    || desktop_contains_green_and_dark(&frame),
                    "renderer-owned composition pixels",
                );
            } else {
                mapped_pixels(&handles[slot], &frame);
                // SAFETY: read-only transfer is deliberately tested without writing.
                let denied = unsafe {
                    MapViewOfFile(
                        handles[slot].as_raw_handle(),
                        windows_sys::Win32::System::Memory::FILE_MAP_WRITE,
                        0,
                        0,
                        4,
                    )
                };
                assert!(
                    denied.Value.is_null(),
                    "renderer must not give client writable pixel slots"
                );
            }
            println!(
                "{kind:?} first frame ready {:?}; actual pixel verification {:?}",
                first_ready,
                first_started.elapsed()
            );
            let first = frame.clone();
            let lease = state.applied(frame).unwrap();
            writer
                .send(&Envelope::new(Payload::Applied(lease)), TIMEOUT)
                .await
                .unwrap();
            if kind == TransportKind::D2dSurface {
                // Present a new candidate at 192 DPI into the other slot,
                // retaining the old displayed slot without retiring/reusing it.
                assert_eq!(first.stride, 0);
                let next_id = id(2);
                state.request(next_id).unwrap();
                let begin = Instant::now();
                writer
                    .send(
                        &Envelope::new(Payload::Snapshot(Box::new(snapshot(2, 1, 192)))),
                        TIMEOUT,
                    )
                    .await
                    .unwrap();
                let Some(Payload::Ready(second)) = reader.receive(TIMEOUT).await.unwrap().payload
                else {
                    panic!("missing 192 DPI D2D frame");
                };
                let ready_time = begin.elapsed();
                assert_eq!(second.stride, 0);
                assert_eq!(second.actual_renderer, wire::RendererKind::Direct2d as i32);
                assert!(second.width > first.width);
                assert!(second.height > first.height);
                assert_ne!(second.lease.unwrap().slot, lease.slot);
                assert!(state.can_apply(&second).unwrap());
                assert!(
                    desktop_contains_green_and_dark(&first),
                    "staging second composition frame disturbed displayed first frame"
                );
                // SAFETY: the second read-only handle is a fresh exclusive
                // surface. The first one remains leased until close; no
                // speculative compositor-retirement acknowledgement.
                unsafe {
                    let surface = composition
                        .CreateSurfaceFromHandle(HANDLE(
                            handles[second.lease.unwrap().slot as usize].as_raw_handle(),
                        ))
                        .unwrap();
                    visual.SetContent(&surface).unwrap();
                    composition.Commit().unwrap();
                    SetWindowPos(
                        host.0,
                        std::ptr::null_mut(),
                        0,
                        0,
                        second.width as i32,
                        second.height as i32,
                        SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
                until(
                    || desktop_contains_green_and_dark(&second),
                    "192 DPI actual D2D candidate pixels",
                );
                println!(
                    "D2D shared surface 192 DPI ready {:?}, actual pixel verification {:?}",
                    ready_time,
                    begin.elapsed()
                );
                let second_lease = state.applied(second).unwrap();
                writer
                    .send(&Envelope::new(Payload::Applied(second_lease)), TIMEOUT)
                    .await
                    .unwrap();
                assert_eq!(state.retiring().count(), 1);
            }
            if kind != TransportKind::SharedBgra {
                // SAFETY: detach the verified test visual before closing generation.
                unsafe {
                    visual.SetContent(None::<&windows::core::IUnknown>).unwrap();
                    composition.Commit().unwrap();
                    ShowWindow(host.0, SW_HIDE);
                }
            }
            writer
                .send(&Envelope::new(Payload::Close(stream())), TIMEOUT)
                .await
                .unwrap();
            println!("renderer-owned {kind:?}: actual pixels and read-only transfer passed");
        });
    }
    drop(target);
}

#[cfg(feature = "independent-presenter")]
#[test]
#[ignore = "requires staged actual renderer and interactive desktop"]
fn actual_tip_copy_presenter() {
    tip_copy_presenter(false, false, false, false, false);
}

#[cfg(feature = "independent-presenter")]
#[test]
#[ignore = "requires staged actual renderer and interactive desktop"]
fn actual_tip_copy_presenter_resizes_slots() {
    tip_copy_presenter(true, false, false, false, false);
}

#[cfg(feature = "independent-presenter")]
#[test]
#[ignore = "requires staged actual renderer and interactive desktop"]
fn actual_tip_strict_backends() {
    tip_copy_presenter(true, true, false, false, false);
}

#[cfg(feature = "independent-presenter")]
#[test]
#[ignore = "requires staged actual renderer and interactive desktop"]
fn actual_tip_persistent_surface() {
    tip_copy_presenter(false, true, true, false, false);
}
#[cfg(feature = "independent-presenter")]
#[test]
#[ignore = "requires staged renderer with capability-rejection fixture"]
fn actual_tip_persistent_surface_fallback() {
    tip_copy_presenter(false, true, true, true, false);
}
#[cfg(feature = "independent-presenter")]
#[test]
#[ignore = "requires staged real renderer and an interactive desktop"]
fn actual_tip_pulls_bgra_handles() {
    tip_copy_presenter(false, true, false, false, true);
}

#[cfg(feature = "independent-presenter")]
#[test]
#[ignore = "requires staged real renderer and an interactive desktop"]
fn actual_tip_pulls_persistent_handles() {
    tip_copy_presenter(false, true, true, false, true);
}

#[cfg(feature = "independent-presenter")]
fn tip_copy_presenter(
    resize_slots: bool,
    strict: bool,
    persistent: bool,
    force_fallback: bool,
    force_pull: bool,
) {
    use crate::graphics::{
        bridge::RemoteDrawRequest, independent::IndependentRenderer,
        remote::identity::endpoint_name,
    };
    use weasel_ipc::render::wire::Lease;
    let binary = std::path::PathBuf::from(
        std::env::var_os("WEASEL_RENDERER_TEST_EXE").expect("set staged renderer"),
    )
    .canonicalize()
    .unwrap();
    let diagnostic_root = tempfile::tempdir().unwrap();
    let nonce = u64::from(std::process::id());
    let name = format!("{}-fixture-{nonce}", endpoint_name().unwrap());
    let worker = Worker(
        Command::new(&binary)
            .arg("--fixture")
            .arg(nonce.to_string())
            .arg(std::env::var("WEASEL_TEST_RENDERER_PREWARM_MODE").unwrap_or_else(|_| "0".into()))
            .env_remove("WEASEL_TEST_DISABLE_PERSISTENT")
            .env_remove("WEASEL_TEST_FORCE_PULL_HANDLES")
            .envs(force_pull.then_some(("WEASEL_TEST_FORCE_PULL_HANDLES", "1")))
            .envs(force_fallback.then_some(("WEASEL_TEST_DISABLE_PERSISTENT", "1")))
            .env("TEMP", diagnostic_root.path())
            .spawn()
            .unwrap(),
    );
    let _sta = crate::process::Sta::new().unwrap();
    // SAFETY: test windows are placed using physical screen coordinates.
    let previous =
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    assert!(!previous.is_null());
    let _dpi = DesktopScope(previous);
    let base = create_window(WS_EX_TOPMOST | WS_EX_NOACTIVATE, 6, 640, 500);
    // SAFETY: test window only, not the user's active application.
    unsafe {
        ShowWindow(base.0, SW_SHOWNOACTIVATE);
    }
    until(|| similar(pixel(42, 42), 0xffffff), "white reference");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            match ClientOptions::new().open(&name) {
                Ok(client) => {
                    let mut pid = 0;
                    assert_ne!(
                        // SAFETY: the live connection identifies the actual test worker.
                        unsafe {
                            windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId(
                                client.as_raw_handle(),
                                &mut pid,
                            )
                        },
                        0
                    );
                    assert_eq!(pid, worker.0.id());
                    break;
                }
                Err(_) => {
                    assert!(Instant::now() < deadline);
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            }
        }
    });
    // Measure native layout without creating a Vello GPU in the fixture host.
    let mut measurements = IndependentRenderer::new_selected(
        crate::graphics::independent::RendererBackend::Direct2d(Default::default()),
    )
    .unwrap();
    let only = std::env::var("WEASEL_TEST_INDEPENDENT_RENDERER").ok();
    for (base_mode, gpu, expected_status) in [
        (
            1,
            "Direct2D",
            crate::render_diagnostics::RenderStatusKind::Direct2dIndependent,
        ),
        (
            1,
            "Direct2D reconnected",
            crate::render_diagnostics::RenderStatusKind::Direct2dIndependent,
        ),
        (
            9,
            "D2D CPU-first",
            crate::render_diagnostics::RenderStatusKind::Direct2dIndependent,
        ),
        (
            3,
            "DX12",
            crate::render_diagnostics::RenderStatusKind::VelloDx12Readback,
        ),
        (
            3,
            "DX12 reconnected",
            crate::render_diagnostics::RenderStatusKind::VelloDx12Readback,
        ),
        (
            4,
            "Vulkan",
            crate::render_diagnostics::RenderStatusKind::VelloVulkanReadback,
        ),
        (
            4,
            "Vulkan reconnected",
            crate::render_diagnostics::RenderStatusKind::VelloVulkanReadback,
        ),
    ] {
        if persistent && !matches!(base_mode, 1 | 3) {
            continue;
        }
        let expected_status = if persistent && !force_fallback {
            if base_mode == 1 {
                crate::render_diagnostics::RenderStatusKind::Direct2dIndependentComposition
            } else {
                crate::render_diagnostics::RenderStatusKind::VelloDx12Composition
            }
        } else {
            expected_status
        };
        if only.as_deref().is_some_and(|v| !gpu.starts_with(v)) {
            continue;
        }
        if gpu.ends_with("reconnected")
            && let Ok(seconds) = std::env::var("WEASEL_TEST_RENDERER_IDLE_SECONDS")
            && let Ok(seconds) = seconds.parse::<u64>()
            && seconds <= 120
        {
            // SAFETY: the fixture owns this non-activating reference HWND.
            unsafe { ShowWindow(base.0, SW_HIDE) };
            thread::sleep(Duration::from_secs(seconds));
            // SAFETY: the same owned fixture window remains live.
            unsafe { ShowWindow(base.0, SW_SHOWNOACTIVATE) };
            until(
                || similar(pixel(42, 42), 0xffffff),
                "white reference after idle",
            );
        }
        let stress = std::env::var_os("WEASEL_TEST_FLICKER_STRESS").is_some();
        if stress && gpu.ends_with("reconnected") {
            continue;
        }
        let mode = if strict {
            if base_mode == 9 { 10 } else { base_mode + 4 }
        } else {
            base_mode
        };
        let host = create_window(
            WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP,
            0,
            640,
            500,
        );
        let mut shared = new_shared_graphics();
        assert_eq!(shared.ensure(), 0);
        let mut window = new_window_graphics();
        let mut prepared = measurements
            .prepare(
                &snapshot(1, 1, 96),
                Lease {
                    id: Some(id(1)),
                    slot: 0,
                },
            )
            .unwrap()
            .unwrap();
        let mut layout = prepared.frame.layout().clone();
        layout.size.width += 7;
        prepared.frame = weasel_core::candidate::frame::make_candidate_frame(
            prepared.frame.content().clone(),
            prepared.frame.status().clone(),
            prepared.frame.style().clone(),
            layout,
            1,
            1.0,
            false,
        );
        prepared.metadata.width += 7;
        let size = prepared.frame.layout().size;
        assert_eq!(
            window.rebuild(
                &shared,
                host.0 as isize,
                size.width as u32,
                size.height as u32,
                0
            ),
            0
        );
        window.remote.expected = Some(binary.clone());
        window.remote.endpoint = Some(name.clone());
        window.remote.test_direct = persistent;
        // SAFETY: owned candidate HWND, no activation or external input.
        unsafe {
            SetWindowPos(
                host.0,
                std::ptr::null_mut(),
                0,
                0,
                size.width,
                size.height,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
            ShowWindow(host.0, SW_SHOWNOACTIVATE);
        }
        let request = || RemoteDrawRequest {
            hwnd: host.0 as isize,
            anchor: Rect {
                left: 40,
                top: 30,
                right: 42,
                bottom: 40,
            },
            work: Rect {
                left: 0,
                top: 0,
                right: 1600,
                bottom: 1000,
            },
            dpi: 96,
            mode,
            reversed: false,
            hover: -1,
            bar_scale: 1.0,
            highlighted_override: -1,
        };
        // First paint schedules the real renderer, not an in-process Vello draw.
        let began = Instant::now();
        assert!(!window.remote_frame(&prepared.frame, request()));
        // Unlike a polling loop, wait for the exact independent message to be
        // posted by the background transport, then paint once.
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let mut message = MSG::default();
            // SAFETY: only peek at the test HWND's value-only remote notification.
            let notified =
                unsafe { PeekMessageW(&mut message, host.0, WM_APP + 2, WM_APP + 2, PM_REMOVE) }
                    != 0;
            if notified {
                break;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            assert!(!remaining.is_zero(), "remote notification never arrived");
            // SAFETY: wait for posted messages on our GUI thread, with no
            // kernel handles. The next PeekMessage selects only the completion
            // notification. This avoids quantizing warm latency at 10 ms.
            let result = unsafe {
                MsgWaitForMultipleObjectsEx(
                    0,
                    std::ptr::null(),
                    (remaining.as_millis() as u32).saturating_add(1),
                    QS_POSTMESSAGE,
                    0,
                )
            };
            assert_ne!(result, windows_sys::Win32::Foundation::WAIT_FAILED);
        }
        if force_fallback {
            until(
                || window.remote_frame(&prepared.frame, request()),
                "capability rejection fell back to authenticated copy transport",
            );
            assert!(
                window
                    .resources
                    .as_ref()
                    .unwrap()
                    .remote_content
                    .borrow()
                    .is_none()
            );
        } else {
            assert!(
                window.remote_frame(&prepared.frame, request()),
                "remote message must present latest frame"
            );
        }
        println!("{gpu}: first presentation {:?}", began.elapsed());
        until(
            || window.remote_frame(&prepared.frame, request()),
            "production copy presenter",
        );
        until(
            || desktop_contains_green_and_dark(&prepared.metadata),
            "copied real pixels",
        );
        until(
            || {
                crate::render_diagnostics::read(
                    &diagnostic_root.path().join("rime.weasel"),
                    crate::process::session_id().unwrap(),
                )
                .unwrap()
                .is_some_and(|status| status.kind == expected_status)
            },
            "actual presented-copy diagnostic",
        );
        if stress {
            use std::sync::atomic::{AtomicBool, Ordering};
            let hit = &prepared.metadata.candidate_hits[0];
            // Find a green interior point, not antialiased text or an edge.
            let marker = (hit.top.max(0) + 2..hit.bottom - 2)
                .find_map(|y| {
                    (hit.left.max(0) + 2..hit.right - 2).find_map(|x| {
                        let (x, y) = (40 + x, 40 + y);
                        [(x, y), (x - 2, y), (x + 2, y), (x, y - 2), (x, y + 2)]
                            .into_iter()
                            .all(|(a, b)| similar(pixel(a, b), 0x00ff00))
                            .then_some((x, y))
                    })
                })
                .expect("opaque interior highlight");
            struct StopSampling<'a>(&'a AtomicBool);
            impl Drop for StopSampling<'_> {
                fn drop(&mut self) {
                    self.0.store(false, Ordering::Release);
                }
            }
            let active = AtomicBool::new(true);
            let begin = Instant::now();
            let count = std::env::var("WEASEL_TEST_FLICKER_COUNT")
                .ok()
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(120)
                .clamp(1, 1000);
            thread::scope(|scope| {
                let _guard = StopSampling(&active);
                let sampler = scope.spawn(|| {
                    let mut samples = Vec::new();
                    // SAFETY: desktop DC belongs to this sampling thread and remains live until release.
                    unsafe {
                        let dc = GetDC(std::ptr::null_mut());
                        assert!(!dc.is_null());
                        while active.load(Ordering::Acquire) {
                            let color = GetPixel(dc, marker.0, marker.1);
                            samples.push((begin.elapsed().as_secs_f64(), color));
                            thread::sleep(Duration::from_millis(2));
                        }
                        ReleaseDC(std::ptr::null_mut(), dc);
                    }
                    samples
                });
                let mut last_chain = window.handles().swap_chain;
                let initial_stream = window.remote.allocation().unwrap().0;
                let mut changed = 0;
                let mut events = Vec::new();
                for revision in 2..2 + count {
                    let mut layout = prepared.frame.layout().clone();
                    layout.size.width =
                        layout.size.width.max(400) + ((revision * 37) % 1200) as i32;
                    let frame = weasel_core::candidate::frame::make_candidate_frame(
                        prepared.frame.content().clone(),
                        prepared.frame.status().clone(),
                        prepared.frame.style().clone(),
                        layout,
                        revision,
                        1.0,
                        false,
                    );
                    let size = frame.layout().size;
                    until(
                        || {
                            window.prepare_remote_frame(&frame, request())
                                == crate::graphics::bridge::RemoteFrameState::Ready
                        },
                        "stress frame ready",
                    );
                    events.push((begin.elapsed().as_secs_f64(), revision));
                    // SAFETY: only the owned fixture HWND and its own graphics context are changed.
                    unsafe {
                        assert_ne!(
                            SetWindowPos(
                                host.0,
                                std::ptr::null_mut(),
                                0,
                                0,
                                size.width,
                                size.height,
                                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW
                            ),
                            0
                        );
                        window
                            .resources
                            .as_ref()
                            .unwrap()
                            .context
                            .SetTarget(None::<&windows::Win32::Graphics::Direct2D::ID2D1Image>);
                    }
                    assert_eq!(window.resize(size.width as u32, size.height as u32), 0);
                    let chain = window.handles().swap_chain;
                    if chain != last_chain {
                        changed += 1;
                    }
                    last_chain = chain;
                    assert!(window.remote_frame(&frame, request()));
                    if persistent && !force_fallback {
                        assert_eq!(
                            window.remote.allocation().unwrap().0,
                            initial_stream,
                            "persistent surface reallocated within capacity"
                        );
                        assert_eq!(
                            window
                                .resources
                                .as_ref()
                                .unwrap()
                                .remote_content
                                .borrow()
                                .as_ref()
                                .unwrap()
                                .stream,
                            initial_stream
                        );
                    }
                    // SAFETY: fixture owns this non-activating HWND.
                    unsafe {
                        assert_ne!(
                            SetWindowPos(
                                host.0,
                                HWND_TOPMOST,
                                40,
                                40,
                                0,
                                0,
                                SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOREDRAW
                            ),
                            0
                        );
                    }
                    thread::sleep(Duration::from_millis(9 + (revision % 27)));
                }
                active.store(false, Ordering::Release);
                let samples = sampler.join().unwrap();
                let white = samples
                    .iter()
                    .filter(|(_, c)| similar(*c, 0xffffff))
                    .count();
                let other = samples
                    .iter()
                    .filter(|(_, c)| !similar(*c, 0xffffff) && !similar(*c, 0x00ff00))
                    .count();
                let mut gaps = 0;
                let mut last = false;
                for (t, c) in &samples {
                    let blank = similar(*c, 0xffffff);
                    if blank && !last {
                        gaps += 1;
                        let closest = events
                            .iter()
                            .min_by(|a, b| (a.0 - t).abs().total_cmp(&(b.0 - t).abs()))
                            .unwrap();
                        println!(
                            "white gap {:.4}s near rev {} delta {:.2}ms",
                            t,
                            closest.1,
                            (t - closest.0) * 1000.0
                        );
                    }
                    last = blank;
                }
                println!(
                    "{gpu}: stress {count} resizes, chain changes {changed}, samples {}, white {white}, gaps {gaps}, other {other}",
                    samples.len()
                );
                if persistent && !force_fallback {
                    assert_eq!(
                        (white, other),
                        (0, 0),
                        "persistent candidate marker blinked"
                    );
                }
            });
            continue;
        }
        // A new revision cannot accidentally reuse the previous frame; two
        // successive copies release their shared mappings to the renderer.
        prepared = measurements
            .prepare(
                &snapshot(2, 1, 96),
                Lease {
                    id: Some(id(2)),
                    slot: 0,
                },
            )
            .unwrap()
            .unwrap();
        let mut layout = prepared.frame.layout().clone();
        layout.size.width += 7;
        prepared.frame = weasel_core::candidate::frame::make_candidate_frame(
            prepared.frame.content().clone(),
            prepared.frame.status().clone(),
            prepared.frame.style().clone(),
            layout,
            2,
            1.0,
            false,
        );
        assert!(!window.remote_frame(&prepared.frame, request()));
        // Deliberately delay consuming the new frame across several display
        // refresh intervals. The existing remotely rendered pixels must
        // remain visible, even in strict mode.
        for _ in 0..4 {
            thread::sleep(Duration::from_millis(20));
            assert!(
                desktop_contains_green_and_dark(&prepared.metadata),
                "pending revision erased the last presented image"
            );
        }
        until(
            || window.remote_frame(&prepared.frame, request()),
            "second copied revision",
        );
        if persistent && !force_fallback {
            let original_stream = window.remote.allocation().unwrap().0;
            let before_surface = window
                .resources
                .as_ref()
                .unwrap()
                .remote_content
                .borrow()
                .as_ref()
                .unwrap()
                .stream;
            assert_eq!(before_surface, original_stream);
            let small_layout = prepared.frame.layout().clone();
            let mut large = small_layout.clone();
            large.size.width += 200;
            let mut oversized = large.clone();
            oversized.size.height = 700;
            let mut grown_stream = None;
            for (revision, layout) in [
                (3, large.clone()),
                (4, small_layout.clone()),
                (5, oversized),
                (6, large),
                (7, small_layout),
            ] {
                let frame = weasel_core::candidate::frame::make_candidate_frame(
                    prepared.frame.content().clone(),
                    prepared.frame.status().clone(),
                    prepared.frame.style().clone(),
                    layout,
                    revision,
                    1.0,
                    false,
                );
                let size = frame.layout().size;
                assert_eq!(
                    window.prepare_remote_frame(&frame, request()),
                    crate::graphics::bridge::RemoteFrameState::Pending
                );
                for _ in 0..4 {
                    thread::sleep(Duration::from_millis(20));
                    assert!(
                        desktop_contains_green_and_dark(&prepared.metadata),
                        "previous surface disappeared during pending update"
                    );
                }
                until(
                    || {
                        window.prepare_remote_frame(&frame, request())
                            == crate::graphics::bridge::RemoteFrameState::Ready
                    },
                    "persistent revision ready",
                );
                assert_eq!(window.resize(size.width as u32, size.height as u32), 0);
                // SAFETY: test-owned window only.
                unsafe {
                    SetWindowPos(
                        host.0,
                        std::ptr::null_mut(),
                        0,
                        0,
                        size.width,
                        size.height,
                        SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
                assert!(window.remote_frame(&frame, request()));
                until(
                    || desktop_contains_green_and_dark(&prepared.metadata),
                    "persistent candidate pixels",
                );
                let stream = window.remote.allocation().unwrap().0;
                let content_stream = window
                    .resources
                    .as_ref()
                    .unwrap()
                    .remote_content
                    .borrow()
                    .as_ref()
                    .unwrap()
                    .stream;
                assert_eq!(stream, content_stream);
                if revision < 5 {
                    assert_eq!(stream, original_stream);
                } else if revision == 5 {
                    assert_ne!(stream, original_stream);
                    grown_stream = Some(stream);
                } else {
                    assert_eq!(Some(stream), grown_stream);
                }
            }
            println!(
                "{gpu}: persistent surface retained across size changes and replaced only on capacity growth"
            );
        }
        if resize_slots {
            let (original_stream, original_capacity) = window.remote.allocation().unwrap();
            assert_eq!(original_capacity, 256 * 1024);
            let small_layout = prepared.frame.layout().clone();
            let mut large_layout = small_layout.clone();
            // Cross the first allocation bucket without changing hit geometry.
            large_layout.size.width = 750;
            large_layout.size.height = 150;
            let mut grown_stream = None;
            let mut expanded = large_layout.clone();
            expanded.size.width += 12;
            for (revision, layout) in [
                (3, large_layout),
                (4, small_layout.clone()),
                (5, expanded),
                (6, small_layout),
            ] {
                let frame = weasel_core::candidate::frame::make_candidate_frame(
                    prepared.frame.content().clone(),
                    prepared.frame.status().clone(),
                    prepared.frame.style().clone(),
                    layout,
                    revision,
                    1.0,
                    false,
                );
                let size = frame.layout().size;
                let before = window.handles().swap_chain;
                assert_eq!(
                    window.prepare_remote_frame(&frame, request()),
                    crate::graphics::bridge::RemoteFrameState::Pending
                );
                for _ in 0..4 {
                    thread::sleep(Duration::from_millis(20));
                    assert!(
                        desktop_contains_green_and_dark(&prepared.metadata),
                        "pending resize erased the last presented image"
                    );
                    assert_eq!(window.handles().swap_chain, before);
                }
                until(
                    || {
                        window.prepare_remote_frame(&frame, request())
                            == crate::graphics::bridge::RemoteFrameState::Ready
                    },
                    "matching resized frame ready",
                );
                // Only now allocate the new target; DComp must still show the
                // old swap chain until the new one has submitted pixels.
                assert_eq!(window.resize(size.width as u32, size.height as u32), 0);
                let resources = window.resources.as_ref().unwrap();
                if revision == 3 {
                    assert_ne!(window.handles().swap_chain, before);
                    assert!(resources.staged.get());
                    assert!(resources.remote_capacity.is_some_and(|(w, h)| w >= size.width as u32 && h >= size.height as u32));
                } else {
                    assert_eq!(
                        window.handles().swap_chain,
                        before,
                        "shrinking must retain the composition surface"
                    );
                    assert!(!resources.staged.get());
                }
                thread::sleep(Duration::from_millis(20));
                assert!(
                    desktop_contains_green_and_dark(&prepared.metadata),
                    "staged resize exposed an empty surface"
                );
                // SAFETY: the fixture owns this non-activating HWND.
                unsafe {
                    SetWindowPos(
                        host.0,
                        std::ptr::null_mut(),
                        0,
                        0,
                        size.width,
                        size.height,
                        SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
                assert!(window.remote_frame(&frame, request()));
                assert!(!window.resources.as_ref().unwrap().staged.get());
                until(
                    || desktop_contains_green_and_dark(&prepared.metadata),
                    "resized copied pixels",
                );
                let (stream, capacity) = window.remote.allocation().unwrap();
                assert_eq!(capacity, 512 * 1024);
                assert_ne!(stream, original_stream);
                if revision > 3 {
                    // Shrinking or growing within capacity keeps the same stream.
                    assert_eq!(stream, grown_stream.expect("grown stream"));
                }
                grown_stream = Some(stream);
            }
        }
        if strict {
            assert!(crate::graphics::strict_remote_mode(mode));
            window.remote_hide();
            window.remote.expected = Some(binary.clone());
            window.remote.endpoint = Some(format!("{name}-absent"));
            assert!(!window.remote_frame(&prepared.frame, request()));
            until(
                || similar(pixel(42, 42), 0xffffff),
                "strict hide/failure clears old pixels",
            );
            assert!(!window.remote_frame(&prepared.frame, request()));
            assert!(!desktop_contains_green_and_dark(&prepared.metadata));
        }
        window.remote_hide();
        assert!(!window.remote_frame(
            &prepared.frame,
            RemoteDrawRequest {
                mode: 0,
                ..request()
            }
        ));
        println!(
            "{gpu}: native host presented two authenticated independent frames and disabled mode fell back"
        );
    }
}

/// Legacy baseline matching the independent presenter's candidate content,
/// host geometry and real native presentation, with no renderer IPC.
#[cfg(feature = "independent-presenter")]
#[test]
#[ignore = "requires interactive desktop; measures native D2D baseline"]
fn actual_legacy_d2d_baseline() {
    use crate::graphics::{
        bridge::{LayoutSettings, RenderInputs},
        remote::model::{checked_rect, model},
    };
    use weasel_core::candidate::{
        chrome::FontSizes, frame::make_candidate_frame, scene::build_render_scene,
    };
    let _sta = crate::process::Sta::new().unwrap();
    // SAFETY: fixture temporarily changes DPI awareness on its own thread.
    let previous =
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    assert!(!previous.is_null());
    let _dpi = DesktopScope(previous);
    let base = create_window(WS_EX_TOPMOST | WS_EX_NOACTIVATE, 6, 640, 500);
    // SAFETY: fixture owns the nonactivating reference HWND.
    unsafe {
        ShowWindow(base.0, SW_SHOWNOACTIVATE);
    }
    until(
        || similar(pixel(42, 42), 0xffffff),
        "legacy white reference",
    );
    crate::graphics::set_vello_requested(false, "auto");
    let mut shared = new_shared_graphics();
    let mut text = new_text_graphics();
    for name in ["cold", "reopen"] {
        let begin = Instant::now();
        let host = create_window(
            WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP,
            0,
            640,
            500,
        );
        assert_eq!(shared.ensure(), 0);
        text.set_factory(&shared);
        let snapshot = snapshot(1, 1, 96);
        let (content, status, style) = model(&snapshot).unwrap();
        text.configure_fonts(
            &style,
            &style,
            FontSizes {
                candidate: style.values.font_point,
                label: style.values.label_font_point,
                comment: style.values.comment_font_point,
            },
            96.0 / 72.0,
        );
        // SAFETY: system metric query uses the fixture's physical DPI.
        let icon_size = unsafe {
            windows_sys::Win32::UI::HiDpi::GetSystemMetricsForDpi(
                windows_sys::Win32::UI::WindowsAndMessaging::SM_CXICON,
                96,
            )
        };
        let mut layout = text.build_layout_owned(
            &content,
            &status,
            &style,
            &style,
            &LayoutSettings {
                work_area: checked_rect(snapshot.work_area).unwrap(),
                factory: 0,
                dpi_font: 96.0 / 72.0,
                dpi_layout: 1.0,
                icon_size,
            },
            Some(&shared.resources.as_ref().unwrap().d2d_factory),
        );
        layout.size.width += 7;
        let frame = make_candidate_frame(content, status, style, layout, 1, 1.0, false);
        let size = frame.layout().size;
        let mut window = new_window_graphics();
        assert_eq!(
            window.rebuild(
                &shared,
                host.0 as isize,
                size.width as u32,
                size.height as u32,
                frame.style().values.antialias_mode
            ),
            0
        );
        // SAFETY: owned nonactivating fixture HWND.
        unsafe {
            SetWindowPos(
                host.0,
                std::ptr::null_mut(),
                0,
                0,
                size.width,
                size.height,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
            ShowWindow(host.0, SW_SHOWNOACTIVATE);
        }
        let scene = build_render_scene(&frame, false, -1, 1.0);
        let formats = text.active_handles();
        let inputs = RenderInputs {
            preedit: formats.preedit,
            candidate: formats.candidate,
            label: formats.label,
            comment: formats.comment,
            shadow_x: frame.style().values.shadow_offset_x,
            shadow_y: frame.style().values.shadow_offset_y,
            blur_radius: frame.style().values.shadow_radius as f32,
        };
        let paint = Instant::now();
        // SAFETY: the frame, scene and native font formats remain on the
        // owning thread and live until presentation completes.
        let outcome = unsafe { window.draw_scene(&text, &scene, frame.style(), &inputs) };
        assert!(
            outcome.hr >= 0,
            "legacy presentation failed {:#x}",
            outcome.hr
        );
        println!(
            "Legacy D2D {name}: first paint {:?}; setup + paint {:?}",
            paint.elapsed(),
            begin.elapsed()
        );
        let presentation = frame.presentation(false);
        let metadata = wire::FrameReady {
            candidate_hits: presentation
                .hits
                .iter()
                .map(|r| wire::Rect {
                    left: r.left,
                    top: r.top,
                    right: r.right,
                    bottom: r.bottom,
                })
                .collect(),
            ..Default::default()
        };
        until(
            || desktop_contains_green_and_dark(&metadata),
            "legacy real pixels",
        );
        drop(window);
        drop(host);
    }
}
