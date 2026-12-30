//! Local and split presentation share the same first-frame and resize gates.
use super::{Device, Inner};
use crate::graphics::{
    bridge::{RemoteDrawRequest, RemoteFrameState},
    strict_remote_mode,
    tip::loader_lock_held,
};
use crate::window::panel::{cursor_location, icon_size, monitor_area};
use weasel_core::candidate::{
    frame::CandidateFrame,
    layout::{Extent, Rect},
    position::{PanelPosition, PanelPositionInput, position_panel},
};
use weasel_render::{MoveDecision, MoveInput};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNA;

struct Painting<'a>(&'a Inner);
impl Drop for Painting<'_> {
    fn drop(&mut self) {
        let p = self.0;
        p.painting.set(false);
        let all = p.release_all.replace(false);
        let window = p.release_window.replace(false);
        if all {
            p.release_resources();
        } else if window
            && p.host.hwnd() == 0
            && let Some(d) = p.device()
        {
            d.borrow_mut().release_window();
        }
    }
}
impl Inner {
    pub(super) fn move_to(&self, caret: Rect) {
        if loader_lock_held() {
            return;
        }
        let mut input = MoveInput {
            caret,
            content_empty: true,
            follow_cursor: false,
            show_status_icon: false,
            cursor: None,
            icon_size: 0,
        };
        if self.external_mode() {
            input.content_empty = self.model.borrow().content.candidates.is_empty();
            let decision = self.state.borrow_mut().move_external(input);
            if decision != MoveDecision::Ignore {
                self.submit_external();
            }
            return;
        }
        let Some(frame) = self
            .frame()
            .filter(|_| self.host.hwnd() != 0 && self.device().is_some())
        else {
            self.state.borrow_mut().move_to(input);
            return;
        };
        self.monitor_changed.set(false);
        input.content_empty = frame.content().is_empty();
        input.show_status_icon = frame.layout().show_status_icon;
        input.follow_cursor = frame.style().values.ascii_tip_follow_cursor
            && input.content_empty
            && !frame.status().composing
            && input.show_status_icon;
        if input.follow_cursor {
            let c = cursor_location();
            input.cursor = c.valid.then_some(c.point);
            input.icon_size = icon_size();
        }
        let decision = self.state.borrow_mut().move_to(input);
        if decision == MoveDecision::Ignore {
            return;
        }
        let first = self.needs_caret() && !self.state.borrow().first_presented();
        if first || self.split() {
            self.remote_adjust.set(true);
            let area = monitor_area(self.state.borrow().input_rect());
            if area.monitor != 0 && area.monitor != self.monitor.get() {
                self.monitor.set(area.monitor);
                self.refresh();
            } else if first {
                if self.state.borrow().show_requested() {
                    self.paint();
                }
            } else {
                self.host.invalidate();
            }
            return;
        }
        let reversed = self.state.borrow().reversed();
        self.reposition(true);
        if decision == MoveDecision::RepositionAndRedraw {
            self.host.invalidate();
            return;
        }
        if self.monitor_changed.get() {
            self.refresh();
            return;
        }
        if let Some(frame) = self.frame()
            && (reversed != self.state.borrow().reversed()
                || !frame.content().auxiliary.text.is_empty()
                || frame.layout().show_status_icon)
        {
            self.host.invalidate();
        }
    }

    pub(super) fn resize(&self) -> bool {
        let Some(frame) = self.frame() else {
            return false;
        };
        let Some(device) = self.device() else {
            return false;
        };
        let size = frame.layout().size;
        let generation = self.state.borrow().generation();
        let hwnd = self.host.hwnd();
        if size.width <= 0 || size.height <= 0 {
            return false;
        }
        let client = self.host.client_rect();
        if !self
            .state
            .borrow()
            .resize_needed(size, client, device.borrow().ready())
        {
            return true;
        }
        // SetWindowPos can reenter refresh and replace the entire snapshot.
        if !self.host.resize(size.width, size.height)
            || self.host.hwnd() != hwnd
            || self.host.hwnd() == 0
            || self.device().is_none()
        {
            return false;
        }
        if generation != self.state.borrow().generation() {
            self.host.request_refresh();
            return false;
        }
        if !device.borrow_mut().resize(size.width, size.height) {
            return false;
        }
        self.state.borrow_mut().record_size(size);
        true
    }
    fn current(&self, frame: &CandidateFrame, window: isize) -> bool {
        window != 0
            && self.host.hwnd() == window
            && self
                .frame
                .borrow()
                .as_ref()
                .is_some_and(|f| f.revision() == frame.revision())
    }
    fn finish_presentation(&self, frame: &CandidateFrame, window: isize, reversed: bool) {
        if !self.current(frame, window) {
            return;
        }
        self.interaction.borrow_mut().presented(frame, reversed);
        let reveal = self.needs_caret() && self.state.borrow_mut().reveal_after_present();
        if reveal {
            self.host.show(SW_SHOWNA);
        }
    }
    fn position(
        &self,
        frame: &CandidateFrame,
        device: &Device,
        adjust: bool,
        size: Extent,
    ) -> (PanelPosition, crate::window::panel::bridge::MonitorArea) {
        let s = self.state.borrow();
        let anchor = s.anchor_rect();
        let area = monitor_area(anchor);
        let position = position_panel(
            frame,
            &PanelPositionInput {
                caret: if adjust { anchor } else { s.input_rect() },
                work_area: area.work,
                window: size,
                dpi_scale: device.borrow().dpi_scale(),
                adjust,
                sticky: s.sticky(),
                reversed: s.reversed(),
            },
        );
        (position, area)
    }
    pub(super) fn reposition(&self, adjust: bool) -> bool {
        let (Some(frame), Some(device)) = (self.frame(), self.device()) else {
            return false;
        };
        if self.host.hwnd() == 0
            || loader_lock_held()
            || (self.needs_caret() && !self.state.borrow().input_valid())
        {
            return false;
        }
        let window = self.host.window_rect();
        let (pos, area) = self.position(
            &frame,
            &device,
            adjust,
            Extent {
                width: window.right - window.left,
                height: window.bottom - window.top,
            },
        );
        if area.monitor != 0 && area.monitor != self.monitor.get() {
            self.monitor.set(area.monitor);
            self.monitor_changed.set(true);
        }
        self.state
            .borrow_mut()
            .positioned(pos.sticky, pos.reversed, pos.origin.y);
        self.host.place(pos.origin.x, pos.origin.y, false)
    }
    pub(super) fn paint(&self) {
        if self.external_mode() {
            self.submit_external();
            return;
        }
        let (Some(frame), Some(device)) = (self.frame(), self.device()) else {
            return;
        };
        if self.painting.get() || self.destroying.get() || loader_lock_held() {
            return;
        }
        let gated = self.needs_caret();
        let first = {
            let s = self.state.borrow();
            if gated && (!s.input_valid() || !s.show_requested() || !frame.status().composing) {
                return;
            }
            gated && !s.first_presented()
        };
        self.painting.set(true);
        let _guard = Painting(self);
        let window = self.host.hwnd();
        let mode = self.model.borrow().mode;
        if self.split() {
            let anchor = self.state.borrow().anchor_rect();
            let (pos, monitor) = self.position(
                &frame,
                &device,
                first || self.remote_adjust.get(),
                frame.layout().size,
            );
            let f = self.interaction.borrow().feedback();
            let request = RemoteDrawRequest {
                hwnd: window,
                anchor,
                work: monitor.work,
                dpi: 0,
                mode,
                reversed: pos.reversed,
                hover: f.hover_index,
                bar_scale: f.bar_scale,
                highlighted_override: f.highlighted_override,
            };
            let result = device.borrow_mut().prepare_remote(&frame, request);
            if result == RemoteFrameState::Pending {
                if !device.borrow().retains_remote(mode) {
                    self.interaction.borrow_mut().unpresented();
                }
                return;
            }
            if result == RemoteFrameState::Ready {
                if !self.resize() || !self.current(&frame, window) {
                    return;
                }
                if first
                    && (!self.host.place(pos.origin.x, pos.origin.y, false)
                        || !self.current(&frame, window)
                        || self.dpi_pending.get())
                {
                    return;
                }
                let presented = device.borrow_mut().present_remote(&frame, request);
                if presented {
                    self.remote_adjust.set(false);
                    self.state
                        .borrow_mut()
                        .positioned(pos.sticky, pos.reversed, pos.origin.y);
                    self.monitor.set(monitor.monitor);
                    if !first {
                        self.host.place(pos.origin.x, pos.origin.y, false);
                    }
                    self.finish_presentation(&frame, window, pos.reversed);
                    return;
                }
            }
            if strict_remote_mode(mode) {
                device.borrow_mut().clear_remote();
                self.interaction.borrow_mut().unpresented();
                return;
            }
            if !self.resize() || !self.current(&frame, window) {
                return;
            }
            if !first {
                self.reposition(self.remote_adjust.get());
            }
            self.remote_adjust.set(false);
        }
        if first
            && (!self.resize()
                || !self.current(&frame, window)
                || !self.reposition(true)
                || !self.current(&frame, window)
                || self.dpi_pending.get())
        {
            return;
        }
        let reversed = self.state.borrow().reversed();
        let feedback = self.interaction.borrow().feedback();
        let presented = device.borrow_mut().draw_frame(
            &frame,
            reversed,
            feedback.hover_index,
            feedback.bar_scale,
            feedback.highlighted_override,
        );
        if presented {
            self.finish_presentation(&frame, window, reversed);
        }
    }
}
