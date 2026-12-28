//! Real isolated regression for a positioned candidate window followed by hover.
use super::*;
use crate::graphics::{
    bridge::{RemoteDrawRequest, RemoteFrameState},
    independent::{IndependentRenderer, RendererBackend},
};
use weasel_core::{
    candidate::{
        frame::{
            CandidateAction, CandidateEvent, InteractionState, PointerPoint, make_candidate_frame,
        },
        position::{PanelPositionInput, position_panel},
    },
    render_backend::D2dDevicePreference,
};
use weasel_ipc::render::wire::Lease;
use weasel_render::{MoveInput, PanelState};

#[test]
#[ignore = "isolated real renderer and hidden HWND; strict independent presentation"]
fn positioned_caret_remains_valid_for_independent_hover() {
    let _sta = crate::process::Sta::new().unwrap();
    let binary = std::path::PathBuf::from(
        std::env::var_os("WEASEL_RENDERER_TEST_EXE").expect("staged renderer"),
    )
    .canonicalize()
    .unwrap();
    let root = tempfile::tempdir().unwrap();
    let nonce = u64::from(std::process::id()) * 100 + 19;
    let endpoint = format!(
        "{}-fixture-{nonce}",
        crate::graphics::independent::endpoint_name().unwrap()
    );
    let _worker = Worker(
        Command::new(&binary)
            .args(["--fixture", &nonce.to_string(), "1"])
            .env("TEMP", root.path())
            .spawn()
            .unwrap(),
    );
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            if ClientOptions::new().open(&endpoint).is_ok() {
                break;
            }
            assert!(Instant::now() < deadline);
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    });
    let mut measure =
        IndependentRenderer::new_selected(RendererBackend::Direct2d(D2dDevicePreference::CpuFirst))
            .unwrap();
    let prepared = measure
        .prepare(
            &snapshot(1, 1, 96),
            Lease {
                id: Some(id(1)),
                slot: 0,
            },
        )
        .unwrap()
        .unwrap();
    let frame = prepared.frame;
    let size = frame.layout().size;
    let work = Rect {
        left: 0,
        top: 0,
        right: 1600,
        bottom: 1000,
    };
    let caret = Rect {
        left: 100,
        top: 985,
        right: 102,
        bottom: 995,
    };
    for mode in [5, 10, 7, 8] {
        let mut state = PanelState::default();
        state.move_to(MoveInput {
            caret,
            content_empty: false,
            follow_cursor: false,
            show_status_icon: false,
            cursor: None,
            icon_size: 0,
        });
        let mut shared = new_shared_graphics();
        assert_eq!(shared.ensure(), 0);
        let host = create_window(
            WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP,
            0,
            640,
            500,
        );
        let mut window = new_window_graphics();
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
        window.remote.endpoint = Some(endpoint.clone());
        window.remote.test_direct = mode == 5;
        let request = |state: &PanelState, hover| RemoteDrawRequest {
            hwnd: host.0 as isize,
            anchor: state.anchor_rect(),
            work,
            dpi: 96,
            mode,
            reversed: false,
            hover,
            bar_scale: 1.0,
            highlighted_override: -1,
        };
        let deadline = Instant::now() + TIMEOUT;
        loop {
            match window.prepare_remote_frame(&frame, request(&state, -1)) {
                RemoteFrameState::Ready => {
                    assert!(window.remote_frame(&frame, request(&state, -1)));
                    break;
                }
                RemoteFrameState::Pending => {}
                state => panic!("initial frame: {state:?}"),
            }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(
            window
                .resources
                .as_ref()
                .unwrap()
                .remote_content
                .borrow()
                .is_some(),
            mode == 5,
            "hardware must use the persistent GPU surface and WARP the compatibility path"
        );
        let placed = position_panel(
            &frame,
            &PanelPositionInput {
                caret: state.input_rect(),
                work_area: work,
                window: size,
                dpi_scale: 1.0,
                adjust: true,
                sticky: false,
                reversed: false,
            },
        );
        assert!(placed.origin.y < caret.top);
        state.positioned(placed.sticky, placed.reversed, placed.origin.y);
        // This is exactly the host sequence: a placement writes the old cached
        // popup Y into input.bottom, then a pointer-only redraw requests a frame.
        assert!(state.input_rect().bottom < state.input_rect().top);
        assert!(state.anchor_rect().top <= state.anchor_rect().bottom);
        assert!(window.remote.shown());
        state.request_show();
        assert!(state.reveal_after_present());
        let anchor = state.anchor_rect();
        let mut refined = caret;
        refined.top -= 1;
        refined.bottom -= 1;
        assert_eq!(
            state.move_to(MoveInput {
                caret: refined,
                content_empty: false,
                follow_cursor: false,
                show_status_icon: false,
                cursor: None,
                icon_size: 0,
            }),
            weasel_render::MoveDecision::Ignore
        );
        assert_eq!(state.anchor_rect(), anchor);
        assert_eq!(state.input_rect().bottom, placed.origin.y);
        let result = window.prepare_remote_frame(&frame, request(&state, 0));
        assert_ne!(
            result,
            RemoteFrameState::Failed,
            "hover redraw rejected after placement"
        );
        assert!(
            window.remote.shown(),
            "the existing candidate frame was cleared"
        );
        // Simulate the actual host press, asynchronous feedback redraw,
        // and mouse-up before a new image or engine highlight arrives.
        let mut interaction = InteractionState::default();
        interaction.publish(&frame);
        interaction.presented(&frame, false);
        let first = frame.presentation(false).hits[0];
        let first_point = PointerPoint {
            x: (first.left + first.right) / 2,
            y: (first.top + first.bottom) / 2,
        };
        assert_eq!(
            interaction
                .press(frame.revision(), first_point, false)
                .action,
            CandidateAction::None
        );
        assert!(interaction.has_press());
        assert_eq!(
            window.prepare_remote_frame(
                &frame,
                RemoteDrawRequest {
                    bar_scale: 0.8,
                    ..request(&state, 0)
                },
            ),
            RemoteFrameState::Pending
        );
        assert!(window.remote_retains_frame(mode));
        assert_eq!(
            interaction.release(first_point, false).action,
            CandidateAction::Select,
            "already-highlighted candidate remains clickable during bar animation"
        );
        let hit = frame.presentation(false).hits[1];
        let point = PointerPoint {
            x: (hit.left + hit.right) / 2,
            y: (hit.top + hit.bottom) / 2,
        };
        assert_eq!(
            interaction.press(frame.revision(), point, false).action,
            CandidateAction::Highlight
        );
        assert_eq!(interaction.pressed_index(), 1);
        assert_eq!(interaction.bar_scale(), 0.8);
        assert_eq!(
            window.prepare_remote_frame(
                &frame,
                RemoteDrawRequest {
                    bar_scale: interaction.bar_scale(),
                    highlighted_override: interaction.pressed_index(),
                    ..request(&state, interaction.hover_index())
                }
            ),
            RemoteFrameState::Pending
        );
        assert!(window.remote_retains_frame(mode));
        assert_eq!(
            interaction.release(point, false),
            CandidateEvent {
                revision: frame.revision(),
                action: CandidateAction::Select,
                index: 1,
            },
            "mouse-up must commit even if both highlight and feedback frame are pending"
        );
        interaction.press(frame.revision(), point, false);
        let mut content = frame.content().clone();
        content.highlighted = 1;
        content.preedit.text = "shu ru'fa".encode_utf16().collect();
        let highlighted = make_candidate_frame(
            content,
            frame.status().clone(),
            frame.style().clone(),
            frame.layout().clone(),
            frame.revision() + 1,
            frame.dpi_scale(),
            false,
        );
        assert!(!interaction.publish(&highlighted));
        assert!(window.remote_retains_frame(mode));
        assert_eq!(interaction.bar_scale(), 0.8);
        let result = window.prepare_remote_frame(
            &highlighted,
            RemoteDrawRequest {
                bar_scale: interaction.bar_scale(),
                highlighted_override: interaction.pressed_index(),
                ..request(&state, interaction.hover_index())
            },
        );
        assert_eq!(result, RemoteFrameState::Pending);
        if !window.remote_retains_frame(mode) {
            interaction.unpresented();
        }
        assert_eq!(
            interaction.release(point, false),
            CandidateEvent {
                revision: highlighted.revision(),
                action: CandidateAction::Select,
                index: 1,
            },
            "release on retained image must commit the selected candidate"
        );
        // New page or lost presentation must never commit old hit targets.
        interaction.press(highlighted.revision(), point, false);
        window.remote_clear();
        assert!(!window.remote_retains_frame(mode));
        interaction.unpresented();
        assert_eq!(
            interaction.release(point, false).action,
            CandidateAction::None
        );
        let frame = make_candidate_frame(
            frame.content().clone(),
            frame.status().clone(),
            frame.style().clone(),
            frame.layout().clone(),
            highlighted.revision() + 1,
            frame.dpi_scale(),
            false,
        );
        let deadline = Instant::now() + TIMEOUT;
        loop {
            match window.prepare_remote_frame(&frame, request(&state, -1)) {
                RemoteFrameState::Ready => {
                    assert!(window.remote_frame(&frame, request(&state, -1)));
                    break;
                }
                RemoteFrameState::Pending => {}
                other => panic!("restore candidate after clearing: {other:?}"),
            }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(2));
        }
        let old_stream = window.remote.allocation().unwrap().0;
        for hover in [0, -1, 1, -1] {
            let deadline = Instant::now() + TIMEOUT;
            loop {
                match window.prepare_remote_frame(&frame, request(&state, hover)) {
                    RemoteFrameState::Ready => {
                        assert!(window.remote_frame(&frame, request(&state, hover)));
                        break;
                    }
                    RemoteFrameState::Pending => assert!(window.remote.shown()),
                    other => panic!("hover redraw {hover}: {other:?}"),
                }
                assert!(Instant::now() < deadline);
                thread::sleep(Duration::from_millis(2));
            }
            assert_eq!(window.remote.allocation().unwrap().0, old_stream);
            assert!(window.remote.shown());
        }
    }
}
