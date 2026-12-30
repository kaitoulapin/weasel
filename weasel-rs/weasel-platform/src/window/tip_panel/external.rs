//! Renderer-owned candidate HWND submission and action routing.
use super::Inner;
use crate::{
    graphics::{bridge::ExternalDrawRequest, tip::loader_lock_held},
    window::panel::{monitor_area, window_dpi},
};
impl Inner {
    pub(super) fn submit_external(&self) {
        if self.host.hwnd() == 0 || self.destroying.get() || loader_lock_held() {
            return;
        }
        let state = self.state.borrow();
        if !state.show_requested() || !state.input_valid() {
            return;
        }
        let anchor = state.anchor_rect();
        drop(state);
        let monitor = monitor_area(anchor);
        if !monitor.valid {
            return;
        }
        let hwnd = self.host.hwnd();
        let parent = self.parent.get();
        let dpi = window_dpi(if parent != 0 { parent } else { hwnd }).y as u32;
        let m = self.model.borrow();
        let submitted = self.external.borrow_mut().submit(
            &m.content,
            &m.status,
            &m.style,
            ExternalDrawRequest {
                hwnd,
                anchor,
                work: monitor.work,
                dpi,
                mode: m.mode,
            },
        );
        drop(m);
        self.state
            .borrow_mut()
            .mark_external_anchor_submitted(submitted);
    }
    pub(super) fn receive_external(&self) {
        if !self.state.borrow().show_requested() || self.destroying.get() {
            return;
        }
        if self.external.borrow().shown() {
            self.state.borrow_mut().reveal_after_present();
        }
        let action = self.external.borrow_mut().take_action();
        self.dispatch_action(action.action, action.index);
    }
}
