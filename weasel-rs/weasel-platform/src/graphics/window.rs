//! Per-HWND graphics lifecycle and rendering path selection.
use super::*;

pub struct WindowGraphics {
    pub(super) resources: Option<WindowResources>,
    pub(super) icons: icon::StatusIcons,
    #[cfg(feature = "independent-presenter")]
    pub(super) remote: remote::client::RemotePresenter,
    #[cfg(feature = "independent-presenter")]
    pub(super) remote_trace: Option<(u8, u64, isize)>,
    #[cfg(feature = "independent-presenter")]
    pub(super) remote_work: (u32, u32),
    #[cfg(feature = "vello-base")]
    pub(super) vello: Option<vello::VelloState>,
    pub(super) _thread: PhantomData<Rc<()>>,
}
pub fn new_window_graphics() -> Box<WindowGraphics> {
    Box::new(WindowGraphics {
        resources: None,
        icons: icon::StatusIcons::default(),
        #[cfg(feature = "independent-presenter")]
        remote: Default::default(),
        #[cfg(feature = "independent-presenter")]
        remote_trace: None,
        #[cfg(feature = "independent-presenter")]
        remote_work: (0, 0),
        #[cfg(feature = "vello-base")]
        vello: None,
        _thread: PhantomData,
    })
}
pub fn independent_remote_mode(mode: u8) -> bool {
    cfg!(feature = "independent-presenter")
        && !weasel_core::render_backend::renderer_owned_mode(mode)
        && weasel_core::render_backend::decode_independent_mode(mode).is_some()
}
pub fn strict_remote_mode(mode: u8) -> bool {
    independent_remote_mode(mode)
        && weasel_core::render_backend::decode_independent_mode(mode)
            .is_some_and(|(_, strict)| strict)
}
impl WindowGraphics {
    #[cfg(feature = "independent-presenter")]
    fn trace_remote(&self, event: impl std::fmt::Display) {
        Self::trace_remote_context(self.remote_trace, event);
    }
    #[cfg(feature = "independent-presenter")]
    fn trace_remote_context(context: Option<(u8, u64, isize)>, event: impl std::fmt::Display) {
        if cfg!(feature = "tsf-diagnostics")
            && let Some((mode, revision, hwnd)) = context
        {
            remote::client::client_trace(
                mode,
                &format!("trace hwnd={hwnd:x} revision={revision} {event}"),
            );
        }
    }
    pub fn prepare_remote_frame(
        &mut self,
        frame: &weasel_core::candidate::frame::CandidateFrame,
        request: bridge::RemoteDrawRequest,
    ) -> bridge::RemoteFrameState {
        #[cfg(feature = "independent-presenter")]
        {
            let strict = strict_remote_mode(request.mode);
            self.remote_trace = strict.then_some((request.mode, frame.revision(), request.hwnd));
            self.remote_work = (
                request.work.right.saturating_sub(request.work.left).max(0) as u32,
                request.work.bottom.saturating_sub(request.work.top).max(0) as u32,
            );
            #[cfg(test)]
            if self.remote.endpoint.is_some() {
                self.remote_trace = None;
            }
            let was_shown = self.remote.shown();
            let hwnd = request.hwnd;
            let state = self.remote.prepare(frame, request);
            if was_shown && state == bridge::RemoteFrameState::Inactive {
                self.trace_remote(format_args!(
                    "inactive hidden={} composing={} candidates={}",
                    frame.hidden(),
                    frame.status().composing,
                    frame.content().candidates.len()
                ));
            }
            // A composing TSF candidate window is still hidden until its
            // first valid frame is placed and presented. Do not spend a WARP
            // draw/present on transparent pixels that cannot be seen. Visible
            // windows and explicit failures keep the existing blank policy.
            let hidden_first = state == bridge::RemoteFrameState::Pending
                && !self.remote.shown()
                && frame.status().composing
                // SAFETY: the request HWND is owned by the calling UI thread.
                && unsafe { windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible(hwnd as _) == 0 };
            if strict
                && (state == bridge::RemoteFrameState::Failed
                    || (state == bridge::RemoteFrameState::Pending
                        && !self.remote.shown()
                        && !hidden_first))
            {
                if self.remote.needs_blank() {
                    if state == bridge::RemoteFrameState::Failed {
                        remote::client::client_trace(request.mode, "request failed; clearing");
                    } else {
                        self.trace_remote("first frame pending; clearing");
                    }
                }
                self.remote_clear();
            }
            state
        }
        #[cfg(not(feature = "independent-presenter"))]
        {
            let _ = (frame, request);
            bridge::RemoteFrameState::Inactive
        }
    }
    pub fn remote_frame(
        &mut self,
        frame: &weasel_core::candidate::frame::CandidateFrame,
        request: bridge::RemoteDrawRequest,
    ) -> bool {
        #[cfg(feature = "independent-presenter")]
        {
            let strict = strict_remote_mode(request.mode);
            if self.prepare_remote_frame(frame, request) != bridge::RemoteFrameState::Ready {
                return false;
            }
            let was_shown = self.remote.shown();
            let staged = self.resources.as_ref().is_some_and(|w| w.staged.get());
            let before_surface = self
                .resources
                .as_ref()
                .and_then(|w| w.remote_content.borrow().as_ref().map(|c| c.stream));
            if let Some(window) = &mut self.resources
                && self.remote.present(window)
            {
                let after_surface = window.remote_content.borrow().as_ref().map(|c| c.stream);
                let direct = after_surface.is_some();
                let staged = if direct {
                    before_surface != after_surface
                } else {
                    staged || before_surface.is_some()
                };
                if staged || !was_shown {
                    #[cfg(feature = "tsf-diagnostics")]
                    {
                        let mut bounds = windows::Win32::Foundation::RECT::default();
                        // SAFETY: GetWindowRect validates the borrowed HWND and writes only bounds.
                        let valid = unsafe {
                            windows::Win32::UI::WindowsAndMessaging::GetWindowRect(
                                HWND(request.hwnd as *mut std::ffi::c_void),
                                &mut bounds,
                            )
                        }
                        .is_ok();
                        self.trace_remote(format_args!(
                        "presented direct={direct} staged={staged} previous_visible={was_shown} bounds_valid={valid} bounds={},{},{},{}",
                        bounds.left, bounds.top, bounds.right, bounds.bottom,
                    ));
                    }
                    #[cfg(not(feature = "tsf-diagnostics"))]
                    self.trace_remote(format_args!(
                        "presented direct={direct} staged={staged} previous_visible={was_shown}"
                    ));
                }
                return true;
            }
            if strict {
                remote::client::client_trace(request.mode, "presentation failed; clearing");
                self.remote_clear();
            }
        }
        #[cfg(not(feature = "independent-presenter"))]
        let _ = (frame, request);
        false
    }
    /// True only while a successfully presented candidate image is retained.
    pub fn remote_retains_frame(&self, mode: u8) -> bool {
        #[cfg(feature = "independent-presenter")]
        {
            independent_remote_mode(mode)
                && self.resources.is_some()
                && self.remote.retains_content(strict_remote_mode(mode))
        }
        #[cfg(not(feature = "independent-presenter"))]
        {
            let _ = mode;
            false
        }
    }
    pub fn remote_clear(&mut self) {
        #[cfg(feature = "independent-presenter")]
        if self.remote.needs_blank()
            && let Some(window) = &mut self.resources
        {
            Self::trace_remote_context(self.remote_trace, "explicit transparent clear");
            // SAFETY: owner thread, no active native draw. Blank only on
            // first/policy transition, explicit failure or hide, not each
            // pending candidate revision.
            unsafe {
                window.context.BeginDraw();
                window.context.Clear(None);
                if window.context.EndDraw(None, None).is_ok()
                    && window.present_composition(0).is_ok()
                {
                    self.remote.mark_blank();
                }
            }
        }
    }
    pub fn remote_hide(&mut self) {
        #[cfg(feature = "independent-presenter")]
        {
            self.trace_remote(format_args!("hide shown={}", self.remote.shown()));
            if self.remote.shown() {
                self.remote_clear();
            }
            self.remote = Default::default();
            self.remote_trace = None;
        }
    }
    pub fn rebuild(
        &mut self,
        shared: &SharedGraphics,
        hwnd: isize,
        width: u32,
        height: u32,
        antialias: i32,
    ) -> i32 {
        self.clear();
        if width == 0 || height == 0 || !crate::window::is_current_thread_window(hwnd) {
            return E_INVALIDARG.0;
        }
        let Some(shared) = &shared.resources else {
            return E_POINTER.0;
        };
        code(
            WindowResources::create(shared, HWND(hwnd as *mut _), width, height, antialias)
                .map(|window| self.resources = Some(window)),
        )
    }
    pub fn resize(&mut self, width: u32, height: u32) -> i32 {
        if width == 0 || height == 0 {
            return E_INVALIDARG.0;
        }
        #[cfg(feature = "independent-presenter")]
        self.trace_remote(format_args!("resize {width}x{height}"));
        code(
            self.resources
                .as_mut()
                .ok_or_else(|| Error::from_hresult(E_POINTER))
                .and_then(|resource| {
                    #[cfg(feature = "independent-presenter")]
                    if self.remote.ready() {
                        return resource.stage_resize(width, height, self.remote_work);
                    }
                    #[cfg(feature = "independent-presenter")]
                    self.remote.invalidate_presentation();
                    resource.resize(width, height)
                }),
        )
    }
    pub fn clear(&mut self) {
        #[cfg(feature = "independent-presenter")]
        {
            self.trace_remote(format_args!(
                "release window resources shown={}",
                self.remote.shown()
            ));
            self.remote = Default::default();
            self.remote_trace = None;
        }
        #[cfg(feature = "vello-base")]
        {
            let _ = self.restore_native_presentation();
            self.vello = None;
        }
        self.resources = None;
    }
    pub fn handles(&self) -> WindowHandles {
        self.resources
            .as_ref()
            .map_or_else(WindowHandles::default, WindowResources::handles)
    }
}

impl Drop for WindowGraphics {
    fn drop(&mut self) {
        self.clear();
    }
}
