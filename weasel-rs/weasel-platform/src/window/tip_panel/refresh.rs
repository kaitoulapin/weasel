//! Immutable candidate frame publication and local/remote refresh policy.
use super::Inner;
use crate::{
    graphics::tip::{loader_lock_held, reset_tip_shared},
    window::panel::monitor_area,
};
use weasel_core::candidate::{
    frame::{make_candidate_frame, make_candidate_frame_reusing_style},
    layout::Rect,
};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;
impl Inner {
    pub(super) fn refresh(&self) {
        if self.host.hwnd() == 0 || self.destroying.get() || loader_lock_held() {
            return;
        }
        if self.painting.get() {
            self.host.request_refresh();
            return;
        }
        if self.external_mode() {
            self.host.show(SW_HIDE);
            if let Some(d) = self.device.borrow_mut().take() {
                d.borrow_mut().release_window();
                reset_tip_shared();
            }
            self.configured_revision.set(None);
            self.frame.borrow_mut().take();
            self.interaction.borrow_mut().reset();
            self.rendered_revision
                .set(Some(self.model.borrow().revision));
            self.submit_external();
            return;
        }
        self.external.borrow_mut().hide();
        self.state
            .borrow_mut()
            .mark_external_anchor_submitted(false);
        let device = self.configure_device(false);
        let m = self.model.borrow();
        if !(0..6).contains(&m.style.values.layout_type) {
            self.frame.borrow_mut().take();
            self.rendered_revision.set(None);
            self.interaction.borrow_mut().clear_current();
            return;
        }
        let area = if m.style.values.layout_type >= 3 {
            monitor_area(self.state.borrow().input_rect()).work
        } else {
            Rect::default()
        };
        let previous = self.frame();
        let revision = self.state.borrow_mut().next_revision();
        let mut d = device.borrow_mut();
        let measured = d.build_layout(&m.content, &m.status, &m.style, area);
        let scale = d.dpi_scale();
        let next = if let Some(previous) = previous.as_ref().filter(|f| f.style() == &m.style) {
            make_candidate_frame_reusing_style(
                m.content.clone(),
                m.status.clone(),
                previous,
                measured,
                revision,
                scale,
                m.in_server,
            )
        } else {
            make_candidate_frame(
                m.content.clone(),
                m.status.clone(),
                m.style.clone(),
                measured,
                revision,
                scale,
                m.in_server,
            )
        };
        let retained = d.retains_remote(m.mode);
        drop(d);
        self.rendered_revision.set(Some(m.revision));
        drop(m);
        if previous.is_some_and(|f| !f.layout().candidates.is_empty())
            && next.layout().candidates.is_empty()
        {
            self.state.borrow_mut().reset_sticky();
        }
        let cancel = self.interaction.borrow_mut().publish(&next);
        *self.frame.borrow_mut() = Some(*next);
        if cancel {
            self.host.cancel_click();
        }
        if self.split() {
            if !retained {
                self.interaction.borrow_mut().unpresented();
            }
            self.paint_or_invalidate();
            return;
        }
        if !self.resize() {
            return;
        }
        if self.preview.get() {
            if !self.preview_positioned.get() && !self.preview_detached.get() {
                self.reposition_preview();
            }
        } else if !self.needs_caret() || self.state.borrow().first_presented() {
            self.reposition(false);
        }
        self.paint_or_invalidate();
    }
    pub(super) fn paint_or_invalidate(&self) {
        let gate = {
            let s = self.state.borrow();
            self.needs_caret() && s.show_requested() && !s.first_presented()
        };
        if gate {
            self.paint();
        } else {
            self.host.invalidate();
        }
    }
}
