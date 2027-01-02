//! GPUI integration for the safe native candidate preview.
use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::collections::BTreeMap;
use weasel_config::{PreviewScope, PreviewSnapshot, ThemeEdit};
use weasel_core::candidate::frame::{
    FrameAttribute, FrameContent, FrameRange, FrameStatus, FrameText,
};
use weasel_platform::preview::{NativePreview, PreviewRequest, system_palette};

pub(crate) fn hwnd(window: &Window) -> Result<isize, String> {
    match HasWindowHandle::window_handle(window)
        .map_err(|error| error.to_string())?
        .as_raw()
    {
        RawWindowHandle::Win32(handle) => Ok(handle.hwnd.get()),
        _ => Err("preview requires a Win32 window".into()),
    }
}

pub(crate) fn pick_desktop_color() -> Result<Option<u32>, String> {
    weasel_platform::preview::pick_desktop_color()
        .map_err(|_| crate::localization::tr("theme-pick-error"))
}

pub(crate) struct Preview(NativePreview);

impl Preview {
    pub(crate) fn new(window: &Window, owner: isize) -> Result<Self, String> {
        NativePreview::new(hwnd(window)?, owner)
            .map(Self)
            .map_err(|error| error.to_string())
    }

    pub(crate) fn update(
        &mut self,
        edit: &ThemeEdit,
        changes: &BTreeMap<String, String>,
        scope: PreviewScope,
    ) -> Result<Vec<u32>, String> {
        update_preview(&mut self.0, &edit.preview, &edit.id, changes, scope)
    }
}

fn text(s: &str) -> FrameText {
    FrameText {
        text: s.encode_utf16().collect(),
        attributes: vec![],
    }
}
fn model() -> (FrameContent, FrameStatus) {
    let mut preedit = text("小狼毫pei se\u{2038}");
    preedit.attributes.push(FrameAttribute {
        range: FrameRange {
            start: 3,
            end: 9,
            cursor: 9,
        },
        kind: 1,
    });
    (
        FrameContent {
            preedit,
            total_pages: 2,
            candidates: ["配色", "陪", "配", "赔", "培"].map(text).to_vec(),
            labels: ["1", "2", "3", "4", "5"].map(text).to_vec(),
            comments: ["pei se", "pei", "pei", "pei", "pei"].map(text).to_vec(),
            ..Default::default()
        },
        FrameStatus {
            schema_id: "luna_pinyin".encode_utf16().collect(),
            schema_name: "朙月拼音".encode_utf16().collect(),
            composing: true,
            ..Default::default()
        },
    )
}
fn update_preview(
    preview: &mut NativePreview,
    snapshot: &PreviewSnapshot,
    preset: &str,
    changes: &BTreeMap<String, String>,
    scope: PreviewScope,
) -> Result<Vec<u32>, String> {
    let resolved = snapshot
        .resolve(preset, changes, scope, system_palette())
        .map_err(|e| e.to_string())?;
    let (content, status) = model();
    preview
        .update(PreviewRequest {
            style: resolved.style,
            content,
            status,
            vello: resolved.vello,
            gpu: resolved.gpu,
        })
        .map_err(|e| e.to_string())?;
    Ok(resolved.colors)
}

#[cfg(test)]
#[allow(unsafe_code, reason = "isolated native preview window test fixture")]
mod tests {
    use super::*;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_OVERLAPPED},
    };

    use weasel_config::color_keys;

    struct FixturePreview(NativePreview);
    impl FixturePreview {
        fn new(window: isize, owner: isize) -> Result<Self, String> {
            NativePreview::new(window, owner)
                .map(Self)
                .map_err(|e| e.to_string())
        }
        fn update(
            &mut self,
            yaml: &str,
            preset: &str,
            changes: &BTreeMap<String, String>,
            scope: PreviewScope,
            count: usize,
        ) -> Result<Vec<u32>, String> {
            if count != color_keys().count() || yaml.contains('\0') {
                return Err("invalid fixture".into());
            }
            static CONFIG: std::sync::Mutex<()> = std::sync::Mutex::new(());
            let _guard = CONFIG
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let root = tempfile::tempdir().map_err(|e| e.to_string())?;
            let shared = root.path().join("shared");
            let user = root.path().join("user");
            std::fs::create_dir_all(&shared).map_err(|e| e.to_string())?;
            std::fs::create_dir_all(user.join("build")).map_err(|e| e.to_string())?;
            std::fs::write(shared.join("weasel.yaml"), yaml).map_err(|e| e.to_string())?;
            let mut traits = rime_api::Traits::new();
            traits
                .set_shared_data_dir(shared.to_str().unwrap())
                .map_err(|e| e.to_string())?;
            traits
                .set_prebuilt_data_dir(shared.to_str().unwrap())
                .map_err(|e| e.to_string())?;
            traits
                .set_user_data_dir(user.to_str().unwrap())
                .map_err(|e| e.to_string())?;
            traits
                .set_log_dir(root.path().to_str().unwrap())
                .map_err(|e| e.to_string())?;
            let mut deployer = rime_api::Deployer::new(traits).map_err(|e| e.to_string())?;
            if !deployer
                .deploy_config_file("weasel.yaml", "config_version")
                .map_err(|e| e.to_string())?
            {
                return Err("native preview fixture deployment failed".into());
            }
            let settings = deployer
                .user_settings("weasel", "Preview fixture")
                .map_err(|e| e.to_string())?;
            let snapshot = PreviewSnapshot::read(&settings, preset).map_err(|e| e.to_string())?;
            drop(settings);
            drop(deployer);
            update_preview(&mut self.0, &snapshot, preset, changes, scope)
        }
    }

    #[test]
    fn rust_preview_resolves_colors_and_global_style() {
        struct Owner(HWND);
        impl Drop for Owner {
            fn drop(&mut self) {
                // SAFETY: the test owns this hidden window on this thread.
                unsafe { DestroyWindow(self.0) };
            }
        }
        let class = "STATIC".encode_utf16().chain([0]).collect::<Vec<_>>();
        // SAFETY: the built-in static class name is NUL-terminated and the
        // window has no parent, menu, or creation data.
        // SAFETY: built-in window class, valid terminated name, no external owner.
        let owner = Owner(unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                null(),
                WS_OVERLAPPED,
                100,
                200,
                640,
                480,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            )
        });
        assert!(!owner.0.is_null());
        let mut preview =
            FixturePreview::new(owner.0 as isize, 0).expect("create static native preview");
        let yaml = "style:\n  font_face: Segoe UI\n  font_point: 14\n  color_scheme: light\n  layout:\n    type: horizontal\npreset_color_schemes:\n  light:\n    color_format: rgba\n    back_color: 0x112233FF\n    text_color: 0x000000FF\n";
        let colors = preview
            .update(
                yaml,
                "light",
                &BTreeMap::new(),
                PreviewScope::PresetColors,
                color_keys().count(),
            )
            .unwrap();
        assert_eq!(colors[0], 0xff332211);
        let changes = BTreeMap::from([("style/layout/border".to_owned(), "3".to_owned())]);
        let colors = preview
            .update(
                yaml,
                "light",
                &changes,
                PreviewScope::GlobalStyle,
                color_keys().count(),
            )
            .unwrap();
        assert_eq!(colors[0], 0xff332211);
    }
    #[test]
    fn rust_preview_validation_and_editor_lifetime() {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let class = "STATIC".encode_utf16().chain([0]).collect::<Vec<_>>();
        // SAFETY: built-in class, no external parent and the test owns the returned window.
        let editor = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                null(),
                WS_OVERLAPPED,
                100,
                200,
                640,
                480,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            )
        };
        assert!(!editor.is_null());
        struct Owner(HWND);
        impl Drop for Owner {
            fn drop(&mut self) {
                if !self.0.is_null() {
                    // SAFETY: the fixture exclusively owns this HWND on its thread.
                    unsafe {
                        DestroyWindow(self.0);
                    }
                }
            }
        }
        let mut owner = Owner(editor);
        let yaml = "style:\n  font_face: Microsoft YaHei\n  font_point: 14\n  layout:\n    type: horizontal\npreset_color_schemes:\n  light:\n    color_format: rgba\n    back_color: 0x112233FF\n    text_color: 0x000000FF\n  other:\n    back_color: 0xFF010203\n";
        let count = color_keys().count();
        assert!(FixturePreview::new(0, 0).is_err());
        let mut preview = FixturePreview::new(editor as isize, 0).unwrap();
        for (key, value, valid) in [
            ("style/layout/border", "+3", true),
            ("style/layout/border", "+", false),
            ("style/layout/border", "4097", false),
            ("style/font_point", "257", false),
            ("style/layout/type", "horizontal", true),
            ("style/layout/type", "horizontal+fullscreen", true),
            ("style/layout/type", "unknown", false),
            ("style/label_format", "%s. %%", true),
            ("style/label_format", "%", false),
            ("style/label_format", "%s%s", false),
            ("style/color_scheme", "other", false),
            ("style/font_face", "abc\0def", false),
        ] {
            let draft = BTreeMap::from([(key.to_owned(), value.to_owned())]);
            assert_eq!(
                preview
                    .update(yaml, "light", &draft, PreviewScope::GlobalStyle, count)
                    .is_ok(),
                valid,
                "{key}: {value}"
            );
        }
        let draft = BTreeMap::from([("back_color".to_owned(), "0xABCDEF80".to_owned())]);
        assert_eq!(
            preview
                .update(yaml, "light", &draft, PreviewScope::PresetColors, count)
                .unwrap()[0],
            0x80efcdab
        );
        assert_eq!(
            preview
                .update(
                    yaml,
                    "light",
                    &BTreeMap::new(),
                    PreviewScope::PresetColors,
                    count
                )
                .unwrap()[0],
            0xff332211
        );
        assert_eq!(
            preview
                .update(
                    yaml,
                    "other",
                    &BTreeMap::new(),
                    PreviewScope::PresetColors,
                    count
                )
                .unwrap()[0],
            0xff010203
        );
        assert!(
            preview
                .update(
                    yaml,
                    "light",
                    &BTreeMap::new(),
                    PreviewScope::PresetColors,
                    count - 1
                )
                .is_err()
        );
        assert!(
            preview
                .update(
                    "abc\0def",
                    "light",
                    &BTreeMap::new(),
                    PreviewScope::PresetColors,
                    count
                )
                .is_err()
        );
        // SAFETY: the fixture owns the editor, and destruction must synchronously detach its preview.
        unsafe {
            DestroyWindow(editor);
        }
        owner.0 = null_mut();
        assert!(
            preview
                .update(
                    yaml,
                    "light",
                    &BTreeMap::new(),
                    PreviewScope::PresetColors,
                    count
                )
                .is_err()
        );
    }

    #[cfg(feature = "preview-pixel-test")]
    #[test]
    #[ignore = "captures the actual premultiplied Direct2D back buffer"]
    fn preview_backbuffer_parity() {
        use std::{fs, path::PathBuf, thread::sleep, time::Duration};
        use weasel_platform::graphics::pixel_test;
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let reference = std::env::var_os("WEASEL_PREVIEW_PARITY")
            .map(PathBuf::from)
            .expect("baseline directory");
        let record = std::env::var_os("WEASEL_PREVIEW_RECORD").is_some();
        fs::create_dir_all(&reference).unwrap();
        let class = "STATIC".encode_utf16().chain([0]).collect::<Vec<_>>();
        struct Owner(HWND);
        impl Drop for Owner {
            fn drop(&mut self) {
                // SAFETY: the test owns this window on the creating thread.
                unsafe {
                    DestroyWindow(self.0);
                }
            }
        }
        // SAFETY: built-in window class, valid terminated name, no external owner.
        let owner = Owner(unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE,
                class.as_ptr(),
                null(),
                WS_POPUP,
                100,
                500,
                640,
                100,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            )
        });
        assert!(!owner.0.is_null());
        // SAFETY: the fixture owns the nonactivating HWND.
        unsafe {
            ShowWindow(owner.0, SW_SHOWNOACTIVATE);
        }
        let mut preview = FixturePreview::new(owner.0 as isize, 0).unwrap();
        for (name, kind, inline, shadow) in [
            ("horizontal", "horizontal", false, 8),
            ("vertical", "vertical", false, 8),
            ("vertical-text", "vertical_text", false, 8),
            ("inline", "horizontal", true, 8),
            ("no-shadow", "vertical", false, 0),
            ("fullscreen-preview", "horizontal_fullscreen", false, 0),
        ] {
            let yaml = format!(
                "style:\n  font_face: Microsoft YaHei UI, Segoe UI Emoji, Segoe UI\n  font_point: 14\n  label_font_point: 10\n  comment_font_point: 10\n  color_scheme: light\n  inline_preedit: {inline}\n  mark_text: '│'\n  layout:\n    type: {kind}\n    margin_x: 12\n    margin_y: 9\n    spacing: 8\n    candidate_spacing: 7\n    hilite_spacing: 4\n    hilite_padding: 4\n    corner_radius: 6\n    round_corner: 4\n    shadow_radius: {shadow}\n    shadow_offset_x: 2\n    shadow_offset_y: 3\npreset_color_schemes:\n  light:\n    back_color: 0xffeeeeee\n    text_color: 0xff101010\n    candidate_text_color: 0xff101010\n    hilited_candidate_back_color: 0xffd6a080\n    hilited_candidate_text_color: 0xff101010\n    shadow_color: 0x80000000\n    border_color: 0xff808080\n"
            );
            pixel_test::start();
            let colors = preview
                .update(
                    &yaml,
                    "light",
                    &BTreeMap::new(),
                    PreviewScope::PresetColors,
                    color_keys().count(),
                )
                .unwrap();
            let mut msg = MSG::default();
            for _ in 0..30 {
                // SAFETY: pump messages only on this fixture thread.
                unsafe {
                    while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
                sleep(Duration::from_millis(10));
            }
            let (w, h, bytes) = pixel_test::finish().expect("actual Direct2D frame");
            assert!(
                bytes
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|p| p[3] > 200 && p[0] < 40 && p[1] < 40 && p[2] < 40),
                "candidate text missing"
            );
            let mut result = Vec::new();
            result.extend(w.to_le_bytes());
            result.extend(h.to_le_bytes());
            for color in colors {
                result.extend(color.to_le_bytes());
            }
            result.extend(bytes);
            let path = reference.join(format!("gpu-{name}.bin"));
            if record {
                fs::write(path, &result).unwrap();
            } else {
                let baseline = fs::read(path).unwrap();
                assert_eq!(baseline.len(), result.len(), "{name} dimensions differ");
                let differences = baseline.iter().zip(&result).filter(|(a, b)| a != b).count();
                assert_eq!(differences, 0, "{name}: differing bytes");
            }
            println!("{name}: {w}x{h}, {} bytes", result.len());
        }
    }
}
