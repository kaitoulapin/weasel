//! Read and edit an isolated librime config document, with no engine session.
use super::{PreviewError, PreviewScope};
use librime_sys::{RimeApi, RimeConfig, rime_get_api};
use std::collections::BTreeMap;
use std::{cell::RefCell, ffi::CString};
use weasel_core::{
    ColorFormat, Style, StyleConfig, apply_style, parse_color,
    theme::{SYSTEM_COLORS, StyleKind, color_keys, style_fields},
};

struct Document {
    api: &'static RimeApi,
    config: RefCell<RimeConfig>,
    palette: std::cell::OnceCell<[u32; 9]>,
}
impl Drop for Document {
    fn drop(&mut self) {
        if !self.config.get_mut().ptr.is_null() {
            // SAFETY: this document alone owns the config pointer.
            unsafe {
                if let Some(close) = self.api.config_close {
                    close(self.config.get_mut());
                }
            }
        }
    }
}
impl Document {
    fn load(yaml: &str) -> Result<Self, PreviewError> {
        let yaml = CString::new(yaml)?;
        // SAFETY: librime returns its process-lifetime API table. The linked SDK version is pinned.
        let api = unsafe { rime_get_api().as_ref() }.ok_or(PreviewError::ResolveFailed)?;
        let mut document = Self {
            api,
            config: RefCell::new(RimeConfig::default()),
            palette: Default::default(),
        };
        let load = api.config_load_string.ok_or(PreviewError::ResolveFailed)?;
        // SAFETY: zero-initialized, uniquely owned config output; terminated input.
        if unsafe { load(document.config.get_mut(), yaml.as_ptr()) } == 0 {
            return Err(PreviewError::ResolveFailed);
        }
        Ok(document)
    }
    fn raw_text<'a>(&self, key: &str, buffer: &'a mut [u8]) -> Option<&'a [u8]> {
        let key = CString::new(key).ok()?;
        buffer.fill(0);
        let mut config = self.config.borrow_mut();
        // SAFETY: config is live and exclusively borrowed; all buffers are bounded and writable.
        let ok = unsafe {
            self.api.config_get_string?(
                &mut *config,
                key.as_ptr(),
                buffer.as_mut_ptr().cast(),
                buffer.len(),
            )
        };
        (ok != 0).then(|| {
            let n = buffer.iter().position(|&b| b == 0).unwrap_or(buffer.len());
            &buffer[..n]
        })
    }
    fn set(&mut self, key: &str, value: &str, kind: StyleKind) -> Result<(), PreviewError> {
        let key = CString::new(key)?;
        let config = self.config.get_mut();
        // SAFETY: exclusive owned config and terminated keys and values; typed values were validated.
        let ok = unsafe {
            match kind {
                StyleKind::Boolean => self
                    .api
                    .config_set_bool
                    .ok_or(PreviewError::ResolveFailed)?(
                    config,
                    key.as_ptr(),
                    i32::from(value == "true"),
                ),
                StyleKind::Integer => self.api.config_set_int.ok_or(PreviewError::ResolveFailed)?(
                    config,
                    key.as_ptr(),
                    value.parse().map_err(|_| PreviewError::ResolveFailed)?,
                ),
                _ => self
                    .api
                    .config_set_string
                    .ok_or(PreviewError::ResolveFailed)?(
                    config,
                    key.as_ptr(),
                    CString::new(value)?.as_ptr(),
                ),
            }
        };
        if ok == 0 {
            Err(PreviewError::ResolveFailed)
        } else {
            Ok(())
        }
    }
    fn format(&self, prefix: &str) -> ColorFormat {
        match self.raw_text(&format!("{prefix}/color_format"), &mut [0; 32]) {
            Some(b"argb") => ColorFormat::Argb,
            Some(b"rgba") => ColorFormat::Rgba,
            _ => ColorFormat::Abgr,
        }
    }
}
fn palette() -> [u32; 9] {
    use windows::UI::ViewManagement::{UIColorType, UISettings};
    use windows_sys::Win32::Graphics::Gdi::{
        COLOR_HIGHLIGHT, COLOR_WINDOW, COLOR_WINDOWTEXT, GetSysColor,
    };
    let settings = UISettings::new().ok();
    let kinds = [
        UIColorType::Accent,
        UIColorType::AccentLight1,
        UIColorType::AccentLight2,
        UIColorType::AccentLight3,
        UIColorType::AccentDark1,
        UIColorType::AccentDark2,
        UIColorType::AccentDark3,
        UIColorType::Foreground,
        UIColorType::Background,
    ];
    std::array::from_fn(|i| {
        settings
            .as_ref()
            .and_then(|s| s.GetColorValue(kinds[i]).ok())
            .map_or_else(
                || {
                    // SAFETY: system color query does not borrow any application object.
                    0xff000000
                        | unsafe {
                            GetSysColor(match i {
                                7 => COLOR_WINDOWTEXT,
                                8 => COLOR_WINDOW,
                                _ => COLOR_HIGHLIGHT,
                            })
                        }
                },
                |c| u32::from_le_bytes([c.R, c.G, c.B, c.A]),
            )
    })
}
impl StyleConfig for Document {
    fn text<'a>(&self, key: &str, buffer: &'a mut [u8]) -> Option<&'a [u8]> {
        let raw = self.raw_text(key, buffer)?;
        if key.starts_with("preset_color_schemes/")
            && key.ends_with("_color")
            && let Some(i) = SYSTEM_COLORS.iter().position(|t| t.as_bytes() == raw)
        {
            let color = self.palette.get_or_init(palette)[i];
            let format = self.format(key.rsplit_once('/')?.0);
            let value = match format {
                ColorFormat::Abgr => color,
                ColorFormat::Argb => {
                    color & 0xff00_ff00 | (color & 0xff) << 16 | (color >> 16) & 0xff
                }
                ColorFormat::Rgba => color.swap_bytes(),
            };
            let literal = format!("0x{value:08X}");
            if buffer.len() <= literal.len() {
                return None;
            }
            buffer[..literal.len()].copy_from_slice(literal.as_bytes());
            return Some(&buffer[..literal.len()]);
        }
        let len = raw.len();
        Some(&buffer[..len])
    }
    fn integer(&self, key: &str) -> Option<i32> {
        let key = CString::new(key).ok()?;
        let mut value = 0;
        let mut config = self.config.borrow_mut();
        // SAFETY: live config, exclusive borrow and writable integer output.
        (unsafe { self.api.config_get_int?(&mut *config, key.as_ptr(), &mut value) } != 0)
            .then_some(value)
    }
    fn boolean(&self, key: &str) -> Option<bool> {
        let key = CString::new(key).ok()?;
        let mut value = 0;
        let mut config = self.config.borrow_mut();
        // SAFETY: live config, exclusive borrow and writable Boolean output.
        (unsafe { self.api.config_get_bool?(&mut *config, key.as_ptr(), &mut value) } != 0)
            .then_some(value != 0)
    }
}
pub(super) struct Resolved {
    pub style: Style,
    pub colors: Vec<u32>,
    pub vello: bool,
    pub gpu: String,
}
pub(super) fn resolve(
    yaml: &str,
    preset: &str,
    changes: &BTreeMap<String, String>,
    scope: PreviewScope,
    color_count: usize,
) -> Result<Resolved, PreviewError> {
    // librime's first-use config component registration is process-global.
    // Serialize detached documents, never hold this guard while drawing or dispatching HWND messages.
    static DOCUMENTS: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _document_guard = DOCUMENTS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for value in [yaml, preset]
        .into_iter()
        .chain(changes.iter().flat_map(|(k, v)| [k.as_str(), v.as_str()]))
    {
        CString::new(value)?;
    }
    if color_count != color_keys().count() {
        return Err(PreviewError::ResolveFailed);
    }
    let mut cfg = Document::load(yaml)?;
    let rabbit = cfg.raw_text("rabbit_config_version", &mut [0; 32]) == Some(b"1")
        && cfg
            .raw_text("config_version", &mut [0; 32])
            .is_some_and(|v| !v.is_empty());
    let vello =
        rabbit && cfg.raw_text("experimental/render_backend", &mut [0; 32]) == Some(b"vello");
    let gpu = cfg
        .raw_text("experimental/vello_gpu_backend", &mut [0; 32])
        .map_or_else(String::new, |v| String::from_utf8_lossy(v).into_owned());
    let prefix = format!("preset_color_schemes/{preset}");
    let format = cfg.format(&prefix);
    for (key, value) in changes {
        if scope == PreviewScope::GlobalStyle {
            let field = style_fields()
                .find(|f| f.key == key)
                .ok_or(PreviewError::ResolveFailed)?;
            if !field.valid(value) {
                return Err(PreviewError::ResolveFailed);
            }
            if key == "style/layout/type" {
                cfg.set("style/fullscreen", "false", StyleKind::Boolean)?;
                cfg.set("style/vertical_text", "false", StyleKind::Boolean)?;
                cfg.set("style/text_orientation", "", StyleKind::Text)?;
            }
            cfg.set(key, value, field.kind)?;
        } else {
            if !color_keys().any(|k| k == key)
                || !(SYSTEM_COLORS.contains(&value.as_str())
                    || parse_color(value.as_bytes(), format).is_some())
            {
                return Err(PreviewError::ResolveFailed);
            }
            cfg.set(&format!("{prefix}/{key}"), value, StyleKind::Text)?;
        }
    }
    let mut style = Style::default();
    apply_style(&cfg, &mut style, true, preset.as_bytes());
    if style.font_face.is_empty() {
        style.font_face = "Microsoft YaHei".encode_utf16().collect();
    }
    if style.label_font_face.is_empty() {
        style.label_font_face = style.font_face.clone();
    }
    if style.comment_font_face.is_empty() {
        style.comment_font_face = style.font_face.clone();
    }
    style.client_caps |= 1;
    if (3..=5).contains(&style.values.layout_type) {
        style.values.layout_type -= 3;
    }
    let v = &style.values;
    let colors = color_keys()
        .map(|key| {
            Some(match key {
                "back_color" => v.back_color,
                "shadow_color" => v.shadow_color,
                "prevpage_color" => v.prevpage_color,
                "nextpage_color" => v.nextpage_color,
                "text_color" => v.text_color,
                "candidate_text_color" => v.candidate_text_color,
                "candidate_back_color" => v.candidate_back_color,
                "border_color" => v.border_color,
                "hilited_text_color" => v.hilited_text_color,
                "hilited_back_color" => v.hilited_back_color,
                "hilited_candidate_text_color" => v.hilited_candidate_text_color,
                "hilited_candidate_back_color" => v.hilited_candidate_back_color,
                "hilited_candidate_shadow_color" => v.hilited_candidate_shadow_color,
                "hilited_shadow_color" => v.hilited_shadow_color,
                "candidate_shadow_color" => v.candidate_shadow_color,
                "candidate_border_color" => v.candidate_border_color,
                "hilited_candidate_border_color" => v.hilited_candidate_border_color,
                "label_color" => v.label_text_color,
                "hilited_label_color" => v.hilited_label_text_color,
                "comment_text_color" => v.comment_text_color,
                "hilited_comment_text_color" => v.hilited_comment_text_color,
                "hilited_mark_color" => v.hilited_mark_color,
                _ => return None,
            })
        })
        .collect::<Option<Vec<_>>>()
        .ok_or(PreviewError::ResolveFailed)?;
    Ok(Resolved {
        style,
        colors,
        vello,
        gpu,
    })
}
