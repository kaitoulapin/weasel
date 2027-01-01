//! Renderer-owned candidate state, placement, interaction and presentation.
use super::*;

pub(super) struct Active {
    pub(super) session: Arc<Session>,
    pub(super) id: FrameId,
    pub(super) reversed: bool,
    pub(super) sticky: bool,
    pub(super) anchor: Rect,
    pub(super) work_area: Rect,
    pub(super) dpi: u32,
    pub(super) target: FocusTarget,
}
pub(super) struct Host {
    pub(super) renderer: LocalCandidateRenderer,
    pub(super) panel: Box<PanelHost>,
    pub(super) native_panel: Option<Box<PanelHost>>,
    pub(super) interaction: InteractionState,
    pub(super) backend: Option<RendererBackend>,
    pub(super) active: Option<Active>,
    pub(super) last_cursor: Option<PointerPoint>,
    pub(super) popup_watch: Option<foreground::PopupWatch>,
}
impl Host {
    fn gpu(&self) -> Option<weasel_core::render_backend::VelloGpuBackend> {
        match self.backend {
            Some(RendererBackend::Vello(gpu)) => Some(gpu),
            _ => None,
        }
    }
    fn native_hwnd(&self) -> Option<isize> {
        self.native_panel
            .as_ref()
            .filter(|panel| panel.vulkan_glass_ready())
            .map(|panel| panel.hwnd())
    }
    fn visible_panel(&self) -> &PanelHost {
        if self.renderer.native_vulkan_presented()
            && let Some(panel) = self.native_panel.as_ref()
        {
            return panel;
        }
        &self.panel
    }
    fn show_current(&self, raise: bool) {
        if self.renderer.native_vulkan_presented() {
            self.panel.show(SW_HIDE);
            if let Some(panel) = self.native_panel.as_ref()
                && (raise || !panel.visible())
            {
                let _ = panel.show_topmost();
            }
        } else {
            if let Some(panel) = self.native_panel.as_ref() {
                panel.show(SW_HIDE);
            }
            if raise || !self.panel.visible() {
                let _ = self.panel.show_topmost();
            }
        }
        self.renderer.report_standalone(self.gpu().is_some());
    }
    pub(super) fn hide(&mut self) {
        self.panel.show(SW_HIDE);
        self.panel.cancel_click();
        if let Some(panel) = self.native_panel.as_ref() {
            panel.show(SW_HIDE);
            panel.cancel_click();
        }
        self.interaction.reset();
        self.last_cursor = None;
        self.popup_watch = None;
        if let Some(active) = self.active.take() {
            active.session.emit(Payload::WindowState(WindowState {
                id: Some(active.id),
                visible: false,
                reversed: false,
            }));
        }
    }
    pub(super) fn reap(&mut self) {
        if self
            .active
            .as_ref()
            .is_some_and(|a| a.session.current_target(a.target.root) != Some(a.target))
        {
            self.hide();
        }
    }
    pub(super) fn restore_popup_order(&mut self) {
        self.reap();
        let Some(active) = self.active.as_ref() else {
            return;
        };
        let panel = self.visible_panel();
        if foreground::host_popup_occludes(panel.hwnd(), active.target)
            && active.session.current_target(active.target.root) == Some(active.target)
        {
            // Revealing a previously obscured HWND can synthesize mouse
            // movement too. Do not treat that as the user's hover selection.
            let cursor = panel::cursor_location();
            self.last_cursor = cursor.valid.then_some(cursor.point);
            let _ = self.visible_panel().show_topmost();
        }
    }
    pub(super) fn update(&mut self, job: Update) -> Result<(), String> {
        let id = job.snapshot.id.ok_or("no frame id")?;
        let Some(target) = job.session.current_target(job.snapshot.foreground_window) else {
            job.session.emit(Payload::WindowState(WindowState {
                id: Some(id),
                visible: false,
                reversed: false,
            }));
            self.reap();
            return Ok(());
        };
        if self.active.as_ref().is_some_and(|a| {
            a.session.pid == job.session.pid
                && a.session.stream.connection_epoch > job.session.stream.connection_epoch
        }) {
            // A delayed packet from an older connection in this process cannot replace a newer window.
            return Ok(());
        }
        if self
            .active
            .as_ref()
            .is_some_and(|a| a.session.stream != job.session.stream)
        {
            self.hide();
        }
        let (content, status, style) = model(&job.snapshot)?;
        let anchor = checked_rect(job.snapshot.anchor)?;
        let work = checked_rect(job.snapshot.work_area)?;
        if status.disabled
            || (!status.composing
                && content.auxiliary.text.is_empty()
                && content.candidates.is_empty())
        {
            self.hide();
            job.session.emit(Payload::WindowState(WindowState {
                id: Some(id),
                visible: false,
                reversed: false,
            }));
            return Ok(());
        }
        if self.backend != Some(job.session.backend) {
            self.renderer.clear();
            match job.session.backend {
                RendererBackend::Direct2d(_) => set_vello_requested(false, "auto"),
                RendererBackend::Vello(gpu) => set_vello_requested(true, gpu.as_config()),
            }
            self.backend = Some(job.session.backend);
        }
        let pref = match job.session.backend {
            RendererBackend::Direct2d(pref) => pref,
            // Vello owns its own hardware GPU; the native composition adapter
            // can use the same WARP-first device as the legacy local host.
            _ => D2dDevicePreference::CpuFirst,
        };
        let dpi = job.snapshot.dpi as f32;
        let size = self
            .renderer
            .prepare_standalone(
                CandidateRequest {
                    hwnd: self.panel.hwnd(),
                    content,
                    status,
                    style,
                    dpi,
                    work_area: work,
                    icon_size: panel::icon_size(),
                    initial_size: Extent {
                        width: 10,
                        height: 10,
                    },
                },
                pref,
            )
            .map_err(|e| e.to_string())?;
        let frame = self.renderer.frame().ok_or("no local frame")?;
        if frame.hidden() || size.width > 8192 || size.height > 8192 {
            self.hide();
            job.session.emit(Payload::WindowState(WindowState {
                id: Some(id),
                visible: false,
                reversed: false,
            }));
            return Ok(());
        }
        // The renderer owns the visible HWND. TIP-side suppression alone
        // cannot cover a caret update queued between presentation and its
        // asynchronous acknowledgement. Retain the actual displayed anchor
        // only for tiny refinements in the same stream, monitor and DPI.
        let anchor = self.active.as_ref().map_or(anchor, |a| {
            if a.session.stream == job.session.stream
                && a.target == target
                && a.work_area == work
                && a.dpi == job.snapshot.dpi
                && !frame.content().candidates.is_empty()
                && !frame.layout().show_status_icon
                && weasel_render::small_caret_refinement(a.anchor, anchor)
            {
                a.anchor
            } else {
                anchor
            }
        });
        let sticky = self.active.as_ref().is_some_and(|a| {
            a.sticky
                && a.anchor.left.abs_diff(anchor.left) < 50
                && a.anchor.top.abs_diff(anchor.top) < 50
        });
        let pos = self
            .renderer
            .position(&PanelPositionInput {
                caret: anchor,
                work_area: work,
                window: size,
                dpi_scale: dpi / 96.0,
                adjust: true,
                sticky,
                reversed: false,
            })
            .ok_or("no candidate placement")?;
        if self.interaction.publish(frame) {
            self.panel.cancel_click();
        }
        // A moved or newly revealed window can receive WM_MOUSEMOVE even
        // though the physical cursor is stationary. Sample before placement.
        let previous = self.visible_panel().window_rect();
        if self.active.is_none()
            || previous.left != pos.origin.x
            || previous.top != pos.origin.y
            || previous.right - previous.left != size.width
            || previous.bottom - previous.top != size.height
        {
            let cursor = panel::cursor_location();
            self.last_cursor = cursor.valid.then_some(cursor.point);
        }
        if !self.panel.resize(size.width, size.height)
            || !self.panel.place(pos.origin.x, pos.origin.y, false)
        {
            return Err("cannot position renderer HWND".into());
        }
        self.renderer.resize(size).map_err(|e| e.to_string())?;
        let gpu = self.gpu();
        let native_hwnd = self.native_panel.as_ref().and_then(|panel| {
            (panel.vulkan_glass_ready()
                && panel.resize(size.width, size.height)
                && panel.place(pos.origin.x, pos.origin.y, false))
            .then(|| panel.hwnd())
        });
        self.renderer
            .present_standalone(pos.reversed, self.interaction.feedback(), gpu, native_hwnd)
            .map_err(|e| e.to_string())?;
        // Recheck after GPU work: a closed connection or lost foreground must never reveal a stale window.
        if job.session.current_target(target.root) != Some(target) {
            self.hide();
            job.session.emit(Payload::WindowState(WindowState {
                id: Some(id),
                visible: false,
                reversed: false,
            }));
            return Ok(());
        }
        self.interaction
            .presented(self.renderer.frame().ok_or("no drawn frame")?, pos.reversed);
        self.active = Some(Active {
            session: job.session,
            id,
            reversed: pos.reversed,
            sticky: pos.sticky,
            anchor,
            work_area: work,
            dpi: job.snapshot.dpi,
            target,
        });
        let pid = target.pid();
        if self
            .popup_watch
            .as_ref()
            .is_none_or(|watch| watch.pid != pid)
        {
            self.popup_watch = foreground::PopupWatch::new(pid);
        }
        self.show_current(true);
        let a = self.active.as_ref().ok_or("no active frame")?;
        a.session.emit(Payload::WindowState(WindowState {
            id: Some(id),
            visible: true,
            reversed: a.reversed,
        }));
        Ok(())
    }
    pub(super) fn event(&mut self, event: Event, hwnd: isize, wparam: usize, lparam: isize) {
        self.reap();
        if !matches!(event, Event::ClickTimer | Event::ClickReleased)
            && self.visible_panel().hwnd() != hwnd
        {
            return;
        }
        let Some(a) = self.active.as_ref() else {
            return;
        };
        let reversed = a.reversed;
        let p = PointerPoint {
            x: (lparam as u16 as i16) as i32,
            y: ((lparam >> 16) as u16 as i16) as i32,
        };
        let mut redraw = false;
        let result = match event {
            Event::MouseDown => {
                self.panel.cancel_click();
                let Some(frame) = self.renderer.frame() else {
                    return;
                };
                let e = self.interaction.press(frame.revision(), p, reversed);
                if self.interaction.has_press() {
                    self.panel.arm_click(1000);
                    redraw = true;
                }
                Some(e)
            }
            Event::MouseUp => {
                self.panel.cancel_click();
                redraw = true;
                Some(self.interaction.release(p, reversed))
            }
            Event::MouseWheel => Some(
                self.interaction
                    .scroll(((wparam >> 16) as u16 as i16) as i32, reversed),
            ),
            Event::MouseMove => {
                // No mouse capture: a release outside may not reach us.
                const MK_LBUTTON: usize = 0x0001;
                if self.interaction.has_press() && wparam & MK_LBUTTON == 0 {
                    self.interaction.cancel_press();
                    self.panel.cancel_click();
                    redraw = true;
                }
                let screen = self.visible_panel().screen_point(p);
                if self.last_cursor.replace(screen) == Some(screen) {
                    None
                } else {
                    let h = self.interaction.hover(p, reversed);
                    redraw |= h.redraw;
                    Some(h.event)
                }
            }
            Event::ClickTimer => {
                self.interaction.end_press_animation();
                redraw = true;
                None
            }
            Event::ClickReleased => {
                self.interaction.cancel_press();
                redraw = true;
                None
            }
            Event::Paint | Event::Refresh => {
                redraw = true;
                None
            }
            _ => None,
        };
        if let Some(CandidateEvent { action, index, .. }) = result {
            let code = match action {
                CandidateAction::Select => 1,
                CandidateAction::Highlight => 2,
                CandidateAction::PreviousPage => 3,
                CandidateAction::NextPage => 4,
                CandidateAction::ScrollUp => 5,
                CandidateAction::ScrollDown => 6,
                _ => 0,
            };
            if code != 0 && a.session.current_target(a.target.root) == Some(a.target) {
                a.session.emit(Payload::WindowAction(WindowAction {
                    id: Some(a.id),
                    action: code,
                    index: u32::try_from(index).unwrap_or(0),
                }));
            }
        }
        let gpu = self.gpu();
        if redraw {
            let native_hwnd = self.native_hwnd();
            if self
                .renderer
                .present_standalone(reversed, self.interaction.feedback(), gpu, native_hwnd)
                .is_err()
            {
                self.hide();
            } else {
                self.reap();
                if self.active.is_some() {
                    self.show_current(false);
                }
            }
        }
    }
}
