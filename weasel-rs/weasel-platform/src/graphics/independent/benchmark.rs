//! Real candidate-frame benchmark in a fresh process; no installed IME access.
use super::*;
use std::time::Instant;
use windows_sys::Win32::System::{
    ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX},
    Threading::GetCurrentProcess,
};
fn memory() -> (usize, usize, usize) {
    let mut counters = PROCESS_MEMORY_COUNTERS_EX {
        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ..Default::default()
    };
    assert_ne!(
        // SAFETY: current process pseudo-handle; correctly sized writable EX counters.
        unsafe {
            K32GetProcessMemoryInfo(
                GetCurrentProcess(),
                (&mut counters as *mut PROCESS_MEMORY_COUNTERS_EX)
                    .cast::<PROCESS_MEMORY_COUNTERS>(),
                counters.cb,
            )
        },
        0
    );
    (
        counters.WorkingSetSize,
        counters.PeakWorkingSetSize,
        counters.PrivateUsage,
    )
}
fn text(s: &str) -> wire::Text {
    wire::Text {
        units: wire::utf16le(&s.encode_utf16().collect::<Vec<_>>()),
        attributes: vec![],
    }
}
fn snapshot(revision: u64, layout: i32, dpi: u32) -> RenderSnapshot {
    let font = text("Microsoft YaHei UI, Segoe UI Emoji, Segoe UI").units;
    RenderSnapshot {
        id: Some(wire::FrameId {
            stream: Some(wire::StreamId {
                session: 1,
                connection_epoch: 1,
                context_generation: 1,
                window_generation: 1,
                surface_generation: 1,
            }),
            revision,
            input_revision: revision,
        }),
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
        content: Some(wire::Content {
            preedit: Some(text("shu ru fa")),
            candidates: ["输入法", "输入", "📚", "しゅ", "한글", "舒"]
                .into_iter()
                .map(text)
                .collect(),
            labels: ["1", "2", "3", "4", "5", "6"]
                .into_iter()
                .map(text)
                .collect(),
            comments: ["", "shu ru", "书", "", "한글", "shu"]
                .into_iter()
                .map(text)
                .collect(),
            highlighted: (revision % 6) as i32,
            last_page: false,
            total_pages: 2,
            ..Default::default()
        }),
        status: Some(wire::Status {
            composing: true,
            ..Default::default()
        }),
        style: Some(wire::StyleSnapshot {
            font_face: font.clone(),
            label_font_face: font.clone(),
            comment_font_face: font,
            font_point: 15,
            label_font_point: 12,
            comment_font_point: 10,
            label_text_format: text("%s.").units,
            layout_type: layout,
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
            shadow_radius: 6,
            shadow_offset_x: 2,
            shadow_offset_y: 3,
            shadow_color: 0x60000000,
            back_color: 0xe0ffffff,
            text_color: 0xff161616,
            candidate_text_color: 0xff161616,
            label_text_color: 0xff161616,
            comment_text_color: 0xff666666,
            hilited_candidate_back_color: 0xffc6e5ac,
            hilited_candidate_text_color: 0xff101010,
            hilited_label_text_color: 0xff101010,
            hilited_comment_text_color: 0xff333333,
            ..Default::default()
        }),
        ..Default::default()
    }
}
#[test]
#[ignore = "run separately per API and algorithm; actual GPU/DirectWrite frame benchmark"]
fn candidate_backend_benchmark() {
    let name = std::env::var("WEASEL_BENCH_RENDERER").expect("d2d, dx12 or vulkan");
    let backend = match name.as_str() {
        "d2d" => RendererBackend::Direct2d(D2dDevicePreference::GpuFirst),
        "d2d-cpu" => RendererBackend::Direct2d(D2dDevicePreference::CpuFirst),
        "dx12" => RendererBackend::Vello(VelloGpuBackend::Dx12),
        "vulkan" => RendererBackend::Vello(VelloGpuBackend::Vulkan),
        _ => panic!("unknown backend"),
    };
    let algorithm = if name.starts_with("d2d") {
        "Direct2D"
    } else {
        weasel_render::vello_backend::algorithm_name()
    };
    let initial = memory();
    let start = Instant::now();
    let mut renderer = IndependentRenderer::new_selected(backend).unwrap();
    let init = start.elapsed();
    let initialized = memory();
    let prewarm_start = Instant::now();
    if std::env::var_os("WEASEL_BENCH_PREWARM").is_some() {
        renderer.prewarm().unwrap();
    }
    let prewarm = prewarm_start.elapsed();
    let warmed = memory();
    let no_readback = std::env::var_os("WEASEL_BENCH_NO_READBACK").is_some();
    let mut times = Vec::new();
    let mut first = 0.0;
    let mut sampled = 0;
    let cycles = std::env::var("WEASEL_BENCH_CYCLES")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(1)
        .clamp(1, 100);
    for revision in 1..=121u64 * cycles {
        let phase = (revision - 1) % 121 + 1;
        // Same horizontal/vertical/vertical-text and DPI sequence for every backend.
        let layout = if phase <= 41 {
            1
        } else if phase <= 81 {
            0
        } else {
            2
        };
        let dpi = if phase <= 81 { 96 } else { 144 };
        let snapshot = snapshot(revision, layout, dpi);
        let started = Instant::now();
        let mut frame = renderer
            .prepare(
                &snapshot,
                Lease {
                    id: snapshot.id,
                    slot: 0,
                },
            )
            .unwrap()
            .expect("visible candidate");
        let (w, h) = (frame.metadata.width, frame.metadata.height);
        let pixels = if no_readback {
            let (RenderDevice::Vello(gpu), PreparedScene::Vello(scene)) =
                (&mut renderer.device, &frame.scene)
            else {
                panic!("GPU-only benchmark requires Vello");
            };
            gpu.render_completed(scene, w, h).unwrap();
            Vec::new()
        } else {
            renderer.render_bgra(&mut frame).unwrap()
        };
        let elapsed = started.elapsed().as_secs_f64() * 1000.0;
        if revision == 1 {
            first = elapsed;
            println!("FIRST_PRIVATE_MIB={:.2}", memory().2 as f64 / 1048576.0);
        } else {
            times.push(elapsed);
        }
        if !no_readback {
            assert_eq!(pixels.len(), (w * h * 4) as usize);
            assert!(
                pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|p| p[3] > 200 && p[0] < 80 && p[1] < 80 && p[2] < 80),
                "text missing"
            );
            assert!(
                pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| p[..3].iter().all(|v| *v <= p[3].saturating_add(1))),
                "not premultiplied"
            );
        }
        if [1, 42, 82].contains(&revision) {
            if no_readback {
                println!("frame {revision}: {w}x{h}, GPU completion");
            } else {
                let hash = pixels.iter().fold(14695981039346656037u64, |a, b| {
                    (a ^ u64::from(*b)).wrapping_mul(1099511628211)
                });
                println!("frame {revision}: {w}x{h}, hash {hash:016x}");
            }
            if !no_readback && let Ok(dir) = std::env::var("WEASEL_BENCH_OUTPUT") {
                let label = if name.starts_with("d2d") {
                    "d2d"
                } else if algorithm.contains("sparse") {
                    "sparse"
                } else {
                    "classic"
                };
                let mut data = w.to_le_bytes().to_vec();
                data.extend(h.to_le_bytes());
                data.extend(pixels);
                std::fs::write(
                    std::path::Path::new(&dir).join(format!("{label}-{name}-{revision}.bgra")),
                    data,
                )
                .unwrap();
            }
            sampled += 1;
        }
    }
    assert_eq!(sampled, 3);
    let hot = memory();
    let (faces, blobs, bytes) = crate::graphics::text::capture::font_cache_report(&renderer.fonts);
    println!("FONT_CACHE faces={faces} blobs={blobs} bytes={bytes}");
    println!(
        "STAGES initial={:.2} initialized={:.2} prewarmed={:.2}",
        initial.2 as f64 / 1048576.0,
        initialized.2 as f64 / 1048576.0,
        warmed.2 as f64 / 1048576.0
    );
    if std::env::var_os("WEASEL_BENCH_ALLOCATOR").is_some()
        && let RenderDevice::Vello(gpu) = &renderer.device
        && let Some(report) = gpu.allocator_report()
    {
        println!(
            "ALLOCATOR allocated_mib={:.2} reserved_mib={:.2} buffers={}",
            report.total_allocated_bytes as f64 / 1048576.0,
            report.total_reserved_bytes as f64 / 1048576.0,
            report.allocations.len()
        );
        let mut allocations = report.allocations;
        allocations.sort_by_key(|a| std::cmp::Reverse(a.size));
        for item in allocations.iter().take(12) {
            println!(
                "ALLOC {:.2} MiB {}",
                item.size as f64 / 1048576.0,
                item.name
            );
        }
    }

    times.sort_by(f64::total_cmp);
    let mib = |bytes: usize| bytes as f64 / (1024.0 * 1024.0);
    println!(
        "BENCH {algorithm} {name} no_readback={no_readback}: init_ms={:.2} prewarm_ms={:.2} first_ms={first:.2} cold_total_ms={:.2} hot_p50_ms={:.2} hot_p95_ms={:.2} hot_p99_ms={:.2} ws_mib={:.2} peak_ws_mib={:.2} private_mib={:.2} private_delta_mib={:.2}",
        init.as_secs_f64() * 1000.0,
        prewarm.as_secs_f64() * 1000.0,
        (init + prewarm).as_secs_f64() * 1000.0 + first,
        times[times.len() / 2],
        times[(times.len() * 95 / 100).saturating_sub(1)],
        times[(times.len() * 99 / 100).saturating_sub(1)],
        mib(hot.0),
        mib(hot.1),
        mib(hot.2),
        mib(hot.2.saturating_sub(initial.2))
    );
}

#[test]
#[ignore = "actual renderer stress across six layouts, larger candidate text and DPI"]
fn candidate_backend_stress() {
    let api = match std::env::var("WEASEL_BENCH_RENDERER").as_deref() {
        Ok("dx12") => VelloGpuBackend::Dx12,
        Ok("vulkan") => VelloGpuBackend::Vulkan,
        _ => panic!("choose dx12 or vulkan"),
    };
    let mut renderer = IndependentRenderer::new_selected(RendererBackend::Vello(api)).unwrap();
    renderer.prewarm().unwrap();
    let mut revision = 1;
    for layout in 0..=5 {
        for dpi in [96, 192] {
            let mut input = snapshot(revision, layout, dpi);
            if let Some(content) = &mut input.content {
                content.candidates = [
                    "输入法配置方案测试",
                    "中文日本語한국어",
                    "📚👨‍👩‍👧‍👦",
                    "🇯🇵✨",
                    "The quick brown fox jumps over the lazy dog",
                    "かな漢字",
                ]
                .into_iter()
                .map(text)
                .collect();
                content.comments = ["长注释 abc", "long comment", "", "", "多语言内容", "かな"]
                    .into_iter()
                    .map(text)
                    .collect();
            }
            if let Some(style) = &mut input.style {
                style.max_width = 600;
                style.max_height = 700;
                style.vertical_text_with_wrap = true;
            }
            let mut frame = renderer
                .prepare(
                    &input,
                    Lease {
                        id: input.id,
                        slot: 0,
                    },
                )
                .unwrap()
                .expect("candidate stress frame");
            let pixels = renderer.render_bgra(&mut frame).unwrap();
            let (w, h) = (frame.metadata.width, frame.metadata.height);
            assert_eq!(pixels.len(), (w * h * 4) as usize);
            assert!(
                pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|p| p[3] > 200 && p[0] < 80 && p[1] < 80 && p[2] < 80),
                "missing text"
            );
            assert!(
                pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| p[..3].iter().all(|v| *v <= p[3].saturating_add(1))),
                "premultiply"
            );
            let hash = pixels.iter().fold(14695981039346656037u64, |a, b| {
                (a ^ u64::from(*b)).wrapping_mul(1099511628211)
            });
            if let Some(dir) = std::env::var_os("WEASEL_STRESS_OUTPUT") {
                let mut data = w.to_le_bytes().to_vec();
                data.extend(h.to_le_bytes());
                data.extend_from_slice(&pixels);
                std::fs::write(
                    std::path::Path::new(&dir).join(format!("layout-{layout}-dpi-{dpi}.bgra")),
                    data,
                )
                .unwrap();
            }
            println!("stress {layout} DPI {dpi}: {w}x{h} {hash:016x}");
            revision += 1;
        }
    }
}
