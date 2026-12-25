//! In-process candidate rendering; the caller owns the presentation HWND.
use super::{
    bridge::{LayoutSettings, RenderInputs},
    *,
};
use weasel_core::{
    Style,
    candidate::{
        chrome::FontSizes,
        frame::{CandidateFrame, FrameContent, FrameStatus, make_candidate_frame},
        layout::{Extent, Rect},
        scene::build_render_scene,
    },
};

/// Owns the device, text formats, immutable candidate frame, and local surface.
/// The caller uses an ordinary HWND host; no TSF or engine session is required.
pub struct LocalCandidateRenderer {
    window: Box<WindowGraphics>,
    text: Box<TextGraphics>,
    shared: Box<SharedGraphics>,
    frame: Option<Box<CandidateFrame>>,
    size: Extent,
    hwnd: isize,
    dpi: f32,
    revision: u64,
}
/// Complete candidate update and placement measurements on the owning thread.
pub struct CandidateRequest {
    pub hwnd: isize,
    pub content: FrameContent,
    pub status: FrameStatus,
    pub style: Style,
    pub dpi: f32,
    pub work_area: Rect,
    pub icon_size: i32,
    pub initial_size: Extent,
}
impl Default for LocalCandidateRenderer {
    fn default() -> Self {
        Self {
            window: new_window_graphics(),
            text: new_text_graphics(),
            shared: new_shared_graphics(),
            frame: None,
            size: Extent::default(),
            hwnd: 0,
            dpi: 0.0,
            revision: 0,
        }
    }
}
impl LocalCandidateRenderer {
    pub fn size(&self) -> Extent {
        self.size
    }
    pub fn clear(&mut self) {
        self.window.clear();
        self.text.clear_cache();
        self.shared.reset();
        self.frame = None;
        self.size = Extent::default();
        self.hwnd = 0;
    }
    pub fn prepare(&mut self, request: CandidateRequest) -> Result<Extent> {
        let CandidateRequest {
            hwnd,
            content,
            status,
            style,
            dpi,
            work_area,
            icon_size,
            initial_size,
        } = request;
        if !crate::window::is_current_thread_window(hwnd) || !dpi.is_finite() || dpi <= 0.0 {
            return Err(Error::from_hresult(E_INVALIDARG));
        }
        let hr = self.shared.ensure();
        if hr < 0 {
            return Err(Error::from_hresult(windows::core::HRESULT(hr)));
        }
        self.text.set_factory(&self.shared);
        if self.dpi != dpi {
            self.text.clear_cache();
            self.dpi = dpi;
        }
        if self.hwnd != hwnd || self.window.resources.is_none() {
            let hr = self.window.rebuild(
                &self.shared,
                hwnd,
                initial_size.width.max(1) as u32,
                initial_size.height.max(1) as u32,
                style.values.antialias_mode,
            );
            if hr < 0 {
                return Err(Error::from_hresult(windows::core::HRESULT(hr)));
            }
            self.hwnd = hwnd;
            self.size = initial_size;
        }
        self.text.configure_fonts(
            &style,
            &style,
            FontSizes {
                candidate: style.values.font_point,
                label: style.values.label_font_point,
                comment: style.values.comment_font_point,
            },
            dpi / 72.0,
        );
        let layout = self.text.build_layout_owned(
            &content,
            &status,
            &style,
            &style,
            &LayoutSettings {
                work_area,
                factory: 0,
                dpi_font: dpi / 72.0,
                dpi_layout: dpi / 96.0,
                icon_size,
            },
            self.shared.resources.as_ref().map(|r| &r.d2d_factory),
        );
        let size = layout.size;
        if size.width <= 0 || size.height <= 0 {
            return Err(Error::from_hresult(E_INVALIDARG));
        }
        self.revision = self.revision.wrapping_add(1);
        self.frame = Some(make_candidate_frame(
            content,
            status,
            style,
            layout,
            self.revision,
            dpi / 96.0,
            false,
        ));
        Ok(size)
    }
    pub fn resize(&mut self, size: Extent) -> Result<()> {
        if size.width <= 0 || size.height <= 0 {
            return Err(Error::from_hresult(E_INVALIDARG));
        }
        if self.size != size {
            let hr = self.window.resize(size.width as u32, size.height as u32);
            if hr < 0 {
                return Err(Error::from_hresult(windows::core::HRESULT(hr)));
            }
            self.size = size;
        }
        Ok(())
    }
    pub fn present(&mut self) -> Result<()> {
        let frame = self
            .frame
            .as_ref()
            .ok_or_else(|| Error::from_hresult(E_POINTER))?;
        let scene = build_render_scene(frame, false, -1, 1.0);
        let formats = self.text.active_handles();
        let scale = self.dpi / 96.0;
        let v = &frame.style().values;
        let inputs = RenderInputs {
            preedit: formats.preedit,
            candidate: formats.candidate,
            label: formats.label,
            comment: formats.comment,
            shadow_x: (scale * v.shadow_offset_x as f32) as i32,
            shadow_y: (scale * v.shadow_offset_y as f32) as i32,
            blur_radius: scale * v.shadow_radius as f32,
        };
        // SAFETY: native format projections are borrowed from this live text owner for the synchronous draw.
        let result = unsafe {
            self.window
                .draw_scene(&self.text, &scene, frame.style(), &inputs)
        };
        if result.hr < 0 {
            return Err(Error::from_hresult(windows::core::HRESULT(result.hr)));
        }
        Ok(())
    }
}
