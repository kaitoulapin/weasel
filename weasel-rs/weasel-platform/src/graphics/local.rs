//! In-process candidate rendering; the caller owns the presentation HWND.
use super::{
    bridge::{LayoutSettings, RenderInputs},
    *,
};
use weasel_core::{
    Style,
    candidate::{
        chrome::FontSizes,
        frame::{
            CandidateFeedback, CandidateFrame, FrameContent, FrameStatus, make_candidate_frame,
        },
        layout::{Extent, Rect},
        scene::build_render_scene_with_highlight,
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
    #[cfg(feature = "independent-renderer")]
    pub(super) fn prewarm_standalone(
        &mut self,
        preference: weasel_core::render_backend::D2dDevicePreference,
        gpu: Option<weasel_core::render_backend::VelloGpuBackend>,
    ) -> std::result::Result<(), String> {
        self.shared
            .ensure_standalone(preference)
            .map_err(|e| e.to_string())?;
        #[cfg(feature = "vello-base")]
        if let Some(gpu) = gpu {
            self.window.prewarm_vello(gpu)?;
        }
        #[cfg(not(feature = "vello-base"))]
        let _ = gpu;
        Ok(())
    }
    #[cfg(feature = "independent-renderer")]
    pub(super) fn prepare_standalone(
        &mut self,
        request: CandidateRequest,
        preference: weasel_core::render_backend::D2dDevicePreference,
    ) -> Result<Extent> {
        self.shared.ensure_standalone(preference)?;
        self.prepare(request)
    }
    pub fn prepare(&mut self, request: CandidateRequest) -> Result<Extent> {
        self.prepare_for_role(request, false)
    }
    pub fn prepare_server(&mut self, request: CandidateRequest) -> Result<Extent> {
        self.prepare_for_role(request, true)
    }
    fn prepare_for_role(&mut self, request: CandidateRequest, in_server: bool) -> Result<Extent> {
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
            // A prewarmed standalone Vello device owns no HWND yet. Retain it
            // when creating its first native composition target.
            #[cfg(feature = "vello-base")]
            let warmed = (self.hwnd == 0).then(|| self.window.vello.take()).flatten();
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
            #[cfg(feature = "vello-base")]
            if warmed.is_some() {
                self.window.vello = warmed;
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
            in_server,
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
    pub fn frame(&self) -> Option<&CandidateFrame> {
        self.frame.as_deref()
    }
    pub fn position(
        &self,
        input: &weasel_core::candidate::position::PanelPositionInput,
    ) -> Option<weasel_core::candidate::position::PanelPosition> {
        Some(weasel_core::candidate::position::position_panel(
            self.frame()?,
            input,
        ))
    }
    pub fn prepare_remote(
        &mut self,
        request: bridge::RemoteDrawRequest,
    ) -> bridge::RemoteFrameState {
        self.frame
            .as_deref()
            .map_or(bridge::RemoteFrameState::Inactive, |frame| {
                self.window.prepare_remote_frame(frame, request)
            })
    }
    pub fn present_remote(&mut self, request: bridge::RemoteDrawRequest) -> bool {
        self.frame
            .as_deref()
            .is_some_and(|frame| self.window.remote_frame(frame, request))
    }
    #[cfg(all(
        test,
        feature = "independent-presenter",
        feature = "independent-renderer"
    ))]
    pub(in crate::graphics) fn configure_fixture_remote(
        &mut self,
        exe: std::path::PathBuf,
        endpoint: String,
        direct: bool,
    ) {
        self.window.remote.expected = Some(exe);
        self.window.remote.endpoint = Some(endpoint);
        self.window.remote.test_direct = direct;
    }
    pub fn hide_remote(&mut self) {
        self.window.remote_hide();
    }
    pub fn clear_remote(&mut self) {
        self.window.remote_clear();
    }
    pub fn present(&mut self) -> Result<()> {
        self.present_reversed(false)
    }
    pub fn present_reversed(&mut self, reversed: bool) -> Result<()> {
        self.present_interaction(reversed, -1)
    }
    pub(super) fn present_interaction(&mut self, reversed: bool, hover: i32) -> Result<()> {
        self.present_impl(
            reversed,
            CandidateFeedback {
                hover_index: hover,
                ..Default::default()
            },
            None,
            None,
            false,
        )
    }
    #[cfg(feature = "independent-renderer")]
    pub(super) fn present_standalone(
        &mut self,
        reversed: bool,
        feedback: CandidateFeedback,
        gpu: Option<weasel_core::render_backend::VelloGpuBackend>,
        native_hwnd: Option<isize>,
    ) -> Result<()> {
        self.present_impl(reversed, feedback, gpu, native_hwnd, true)
    }
    #[cfg(feature = "independent-renderer")]
    pub(super) fn native_vulkan_presented(&self) -> bool {
        self.window.native_vulkan_presented()
    }
    #[cfg(feature = "independent-renderer")]
    pub(super) fn report_standalone(&self, vello: bool) {
        if vello {
            self.window.report_vello_presentation(true);
        } else {
            use crate::render_diagnostics::{self, RenderStatusKind};
            render_diagnostics::presented(
                RenderStatusKind::Direct2dIndependentComposition,
                self.shared
                    .resources
                    .as_ref()
                    .and_then(|r| r.drawing_device),
                "Renderer-owned HWND",
            );
        }
    }

    fn present_impl(
        &mut self,
        reversed: bool,
        feedback: CandidateFeedback,
        gpu: Option<weasel_core::render_backend::VelloGpuBackend>,
        native_hwnd: Option<isize>,
        standalone: bool,
    ) -> Result<()> {
        let frame = self
            .frame
            .as_ref()
            .ok_or_else(|| Error::from_hresult(E_POINTER))?;
        let scene = build_render_scene_with_highlight(
            frame,
            reversed,
            feedback.hover_index,
            feedback.bar_scale,
            feedback.highlighted_override,
        );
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
            #[cfg(feature = "vello-base")]
            if let Some(gpu) = gpu {
                self.window.draw_scene_vello_window(
                    &self.text,
                    &scene,
                    frame.style(),
                    &inputs,
                    gpu,
                    if standalone {
                        super::vello_draw::VelloTarget::Owned(native_hwnd)
                    } else {
                        super::vello_draw::VelloTarget::Local
                    },
                )
            } else if standalone {
                self.window
                    .draw_scene_d2d(&self.text, &scene, frame.style(), &inputs, false)
            } else {
                self.window
                    .draw_scene(&self.text, &scene, frame.style(), &inputs)
            }
            #[cfg(not(feature = "vello-base"))]
            {
                let _ = (gpu, native_hwnd, standalone);
                self.window
                    .draw_scene(&self.text, &scene, frame.style(), &inputs)
            }
        };
        if result.hr < 0 {
            return Err(Error::from_hresult(windows::core::HRESULT(result.hr)));
        }
        Ok(())
    }
}
