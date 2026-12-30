use super::*;
use weasel_core::candidate::{layout::Rect, scene::TextDirection};
use windows::core::w;

#[test]
fn local_font_fragment_outlives_file_and_factory_and_drops_on_another_thread() {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    let path = std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap())
        .join("Fonts")
        .join("arial.ttf");
    let expected = std::fs::read(&path).unwrap();
    let path = path
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect::<Vec<_>>();
    // SAFETY: path is terminated, factory/file/key remain alive through
    // the stream acquisition, and the returned fragment owns the stream.
    let blob = unsafe {
        let factory = DWriteCreateFactory::<IDWriteFactory2>(DWRITE_FACTORY_TYPE_ISOLATED).unwrap();
        let file = factory
            .CreateFontFileReference(PCWSTR(path.as_ptr()), None)
            .unwrap();
        let loader = file.GetLoader().unwrap();
        assert!(loader.cast::<IDWriteLocalFontFileLoader>().is_ok());
        let (mut key, mut size) = (std::ptr::null_mut(), 0);
        file.GetReferenceKey(&mut key, &mut size).unwrap();
        let stream = loader.CreateStreamFromKey(key, size).unwrap();
        Blob::new(Arc::new(LocalFontFragment(
            FontFragment::read(stream).unwrap(),
        )))
    };
    let cloned = blob.clone();
    assert_eq!(blob.as_ref(), expected.as_slice());
    drop(blob);
    std::thread::spawn(move || {
        assert_eq!(cloned.as_ref(), expected.as_slice());
        // Last owner releases the fragment and stream on this thread.
        drop(cloned);
    })
    .join()
    .unwrap();
}

fn layout(
    factory: &IDWriteFactory2,
    text: &str,
    direction: TextDirection,
    decorate: bool,
) -> (IDWriteTextLayout, Vector2) {
    // SAFETY: the factory and layout are owned on this test thread.
    let format = unsafe {
        factory.CreateTextFormat(
            w!("Microsoft YaHei UI"),
            None::<&IDWriteFontCollection>,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            24.0,
            w!("zh-CN"),
        )
    }
    .unwrap()
    .cast::<IDWriteTextFormat1>()
    .unwrap();
    let text = text.encode_utf16().collect::<Vec<_>>();
    let (layout, origin) = super::super::super::text::prepare_draw_layout(
        factory,
        &format,
        &text,
        Rect {
            left: 8,
            top: 8,
            right: 300,
            bottom: 300,
        },
        direction,
    )
    .unwrap();
    if decorate {
        // SAFETY: the range is bounded by the UTF-16 string.
        unsafe {
            layout
                .SetUnderline(
                    true,
                    DWRITE_TEXT_RANGE {
                        startPosition: 0,
                        length: text.len() as u32,
                    },
                )
                .unwrap();
            layout
                .SetStrikethrough(
                    true,
                    DWRITE_TEXT_RANGE {
                        startPosition: 0,
                        length: text.len() as u32,
                    },
                )
                .unwrap();
        }
    }
    (layout, origin)
}

#[test]
fn variable_layout_uses_native_axis_values() {
    // SAFETY: the isolated factory is owned by this test thread.
    let factory =
        unsafe { DWriteCreateFactory::<IDWriteFactory2>(DWRITE_FACTORY_TYPE_ISOLATED) }.unwrap();
    let services = CaptureServices::new(&factory).unwrap();
    let fonts = Fonts::default();
    // SAFETY: factory and layout are owned on this test thread.
    let format = unsafe {
        factory.CreateTextFormat(
            w!("Bahnschrift"),
            None::<&IDWriteFontCollection>,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            24.0,
            w!("en-US"),
        )
    }
    .unwrap();
    let text = "WideABC".encode_utf16().collect::<Vec<_>>();
    let mut locations = Vec::new();
    for (weight, width) in [(300.0, 75.0), (700.0, 100.0)] {
        // SAFETY: the text and native format remain live for creation.
        let layout = unsafe { factory.CreateTextLayout(&text, &format, 300.0, 80.0) }.unwrap();
        let native = layout.cast::<IDWriteTextLayout4>().unwrap();
        // SAFETY: range is bounded by the native UTF-16 layout.
        unsafe {
            native
                .SetFontAxisValues(
                    &[
                        DWRITE_FONT_AXIS_VALUE {
                            axisTag: DWRITE_FONT_AXIS_TAG_WEIGHT,
                            value: weight,
                        },
                        DWRITE_FONT_AXIS_VALUE {
                            axisTag: DWRITE_FONT_AXIS_TAG_WIDTH,
                            value: width,
                        },
                    ],
                    DWRITE_TEXT_RANGE {
                        startPosition: 0,
                        length: text.len() as u32,
                    },
                )
                .unwrap();
        }
        let primitives =
            capture_layout(&services, &fonts, &layout, Vector2::default(), 0xff000000).unwrap();
        let mut runs = primitives
            .into_iter()
            .filter_map(|primitive| match primitive {
                TextPrimitive::Glyphs(run) => Some(run),
                _ => None,
            });
        let run = runs.next().unwrap();
        assert!(
            run.normalized_coords.len() >= 2,
            "Bahnschrift axes not captured"
        );
        locations.push(run.normalized_coords);
    }
    assert_ne!(locations[0], locations[1]);
    assert!(
        locations
            .iter()
            .all(|value| value.iter().any(|coordinate| *coordinate != 0))
    );
}

#[test]
fn simulated_faces_emit_actual_native_outlines() {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    // SAFETY: the isolated factory is owned by this test thread.
    let factory =
        unsafe { DWriteCreateFactory::<IDWriteFactory2>(DWRITE_FACTORY_TYPE_ISOLATED) }.unwrap();
    let file = std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap())
        .join("Fonts")
        .join("arial.ttf");
    let file = file
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect::<Vec<_>>();
    // SAFETY: the null-terminated path and file references are live.
    let file = unsafe { factory.CreateFontFileReference(PCWSTR(file.as_ptr()), None) }.unwrap();
    let mut shapes = Vec::new();
    for simulation in [
        DWRITE_FONT_SIMULATIONS_NONE,
        DWRITE_FONT_SIMULATIONS_BOLD,
        DWRITE_FONT_SIMULATIONS_OBLIQUE,
        DWRITE_FONT_SIMULATIONS_BOLD | DWRITE_FONT_SIMULATIONS_OBLIQUE,
    ] {
        // SAFETY: the font file and factory are valid for face creation.
        let face = unsafe {
            factory.CreateFontFace(
                DWRITE_FONT_FACE_TYPE_TRUETYPE,
                &[Some(file.clone())],
                0,
                simulation,
            )
        }
        .unwrap();
        // SAFETY: the font face is live.
        let actual = unsafe { face.GetSimulations() };
        assert_eq!(actual, simulation);
        let chars = [u32::from('A'), u32::from('B')];
        let mut ids = [0u16; 2];
        // SAFETY: both arrays contain exactly two entries.
        unsafe {
            face.GetGlyphIndices(chars.as_ptr(), chars.len() as u32, ids.as_mut_ptr())
                .unwrap();
        }
        let run = DWRITE_GLYPH_RUN {
            fontEmSize: 32.0,
            glyphCount: ids.len() as u32,
            glyphIndices: ids.as_ptr(),
            ..Default::default()
        };
        let shape = outline::native_outline(&face, &run, Affine::IDENTITY, 0xff000000).unwrap();
        assert!(!shape.path.is_empty());
        shapes.push(shape.path);
    }
    for shape in shapes.iter().skip(1) {
        assert_ne!(shape.elements(), shapes[0].elements());
    }
    // The actual layout callback, not just a manually created run, must
    // select the outline primitive for an algorithmic italic face.
    // SAFETY: the factory remains live on this thread.
    let format = unsafe {
        factory.CreateTextFormat(
            w!("KaiTi"),
            None::<&IDWriteFontCollection>,
            DWRITE_FONT_WEIGHT_BOLD,
            DWRITE_FONT_STYLE_ITALIC,
            DWRITE_FONT_STRETCH_NORMAL,
            24.0,
            w!("zh-CN"),
        )
    }
    .unwrap();
    let text = "中文".encode_utf16().collect::<Vec<_>>();
    // SAFETY: native format and UTF-16 input remain live for creation.
    let layout = unsafe { factory.CreateTextLayout(&text, &format, 300.0, 80.0) }.unwrap();
    let primitives = capture_layout(
        &CaptureServices::new(&factory).unwrap(),
        &Fonts::default(),
        &layout,
        Vector2::default(),
        0xff000000,
    )
    .unwrap();
    assert!(
        primitives
            .iter()
            .any(|primitive| matches!(primitive, TextPrimitive::Outline(_)))
    );
}

#[test]
fn simulated_emoji_retains_native_palette_layers() {
    // SAFETY: the isolated factory and its layouts stay on this test thread.
    let factory =
        unsafe { DWriteCreateFactory::<IDWriteFactory2>(DWRITE_FACTORY_TYPE_ISOLATED) }.unwrap();
    // SAFETY: the native factory is live; the requested color font is part of Windows.
    let format = unsafe {
        factory.CreateTextFormat(
            w!("Segoe UI Emoji"),
            None::<&IDWriteFontCollection>,
            DWRITE_FONT_WEIGHT_BOLD,
            DWRITE_FONT_STYLE_ITALIC,
            DWRITE_FONT_STRETCH_NORMAL,
            24.0,
            w!("en-US"),
        )
    }
    .unwrap();
    let text = "📚👩‍💻".encode_utf16().collect::<Vec<_>>();
    // SAFETY: text and format remain live for the layout creation.
    let layout = unsafe { factory.CreateTextLayout(&text, &format, 300.0, 80.0) }.unwrap();
    let primitives = capture_layout(
        &CaptureServices::new(&factory).unwrap(),
        &Fonts::default(),
        &layout,
        Vector2::default(),
        0xff000000,
    )
    .unwrap();
    let chromatic_layers = primitives
        .iter()
        .filter(|primitive| {
            if let TextPrimitive::Outline(outline) = primitive {
                let r = outline.color as u8;
                let g = (outline.color >> 8) as u8;
                let b = (outline.color >> 16) as u8;
                !outline.path.is_empty() && (r != g || g != b)
            } else {
                false
            }
        })
        .count();
    assert!(
        chromatic_layers >= 2,
        "simulated color glyphs must not be flattened"
    );
}

#[test]
fn native_layout_reports_upright_cjk_and_rotated_latin() {
    // SAFETY: the isolated factory and callbacks stay on this test thread.
    let factory =
        unsafe { DWriteCreateFactory::<IDWriteFactory2>(DWRITE_FACTORY_TYPE_ISOLATED) }.unwrap();
    let services = CaptureServices::new(&factory).unwrap();
    let fonts = Fonts::default();
    for direction in [TextDirection::VerticalLtr, TextDirection::VerticalRtl] {
        for (text, upright) in [
            ("中文、。", true),
            ("ABC", false),
            ("日本語", true),
            ("한글", true),
        ] {
            let (layout, origin) = layout(&factory, text, direction, false);
            let primitives =
                capture_layout(&services, &fonts, &layout, origin, 0xff000000).unwrap();
            let glyphs = primitives
                .iter()
                .filter_map(|primitive| match primitive {
                    TextPrimitive::Glyphs(run) => Some(run),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert!(!glyphs.is_empty(), "{text}");
            for run in glyphs {
                let [a, b, _, _, _, _] = run.transform.as_coeffs();
                assert!(
                    if upright {
                        (a - 1.0).abs() < 0.01 && b.abs() < 0.01
                    } else {
                        a.abs() < 0.01 && (b - 1.0).abs() < 0.01
                    },
                    "{text}: {:?}",
                    run.transform
                );
                assert!(
                    run.glyphs
                        .iter()
                        .all(|glyph| glyph.x.is_finite() && glyph.y.is_finite())
                );
            }
        }
    }
}

#[test]
fn underline_and_strike_follow_the_native_baseline() {
    // SAFETY: the isolated factory and callbacks stay on this test thread.
    let factory =
        unsafe { DWriteCreateFactory::<IDWriteFactory2>(DWRITE_FACTORY_TYPE_ISOLATED) }.unwrap();
    let services = CaptureServices::new(&factory).unwrap();
    let fonts = Fonts::default();
    for direction in [
        TextDirection::Horizontal,
        TextDirection::VerticalLtr,
        TextDirection::VerticalRtl,
    ] {
        let (layout, origin) = layout(&factory, "中文ABC", direction, true);
        let primitives = capture_layout(&services, &fonts, &layout, origin, 0xff000000).unwrap();
        let lines = primitives
            .iter()
            .filter_map(|primitive| match primitive {
                TextPrimitive::Decoration(line) => Some(line),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert!(lines.len() >= 2);
        assert!(lines.iter().any(|line| line.offset > 0.0));
        assert!(lines.iter().any(|line| line.offset < 0.0));
        for line in lines {
            assert!(line.width > 0.0 && line.thickness > 0.0);
            let [a, b, _, _, _, _] = line.transform.as_coeffs();
            assert!(
                if direction == TextDirection::Horizontal {
                    a.abs() > 0.99 && b.abs() < 0.01
                } else {
                    a.abs() < 0.01 && b.abs() > 0.99
                },
                "{direction:?}: {:?}",
                line.transform
            );
        }
    }
}
