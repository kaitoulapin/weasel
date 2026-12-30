//! Pointer events keep the frame revision and callback lifetime separate.
use super::Inner;
use crate::{graphics::tip::loader_lock_held, window::panel::bridge::Event};
use weasel_core::candidate::{
    frame::{CandidateAction, CandidateEvent, CandidateFrame, PointerPoint},
    layout::Rect,
};
use windows_sys::Win32::{Foundation::RECT, UI::WindowsAndMessaging::SW_HIDE};

fn point(lp: isize) -> PointerPoint {
    PointerPoint {
        x: (lp as u16 as i16) as i32,
        y: ((lp >> 16) as u16 as i16) as i32,
    }
}
impl Inner {
    fn interactive_frame(&self) -> Option<CandidateFrame> {
        if self.destroying.get()
            || !self
                .interaction
                .borrow()
                .can_interact(self.state.borrow().reversed())
        {
            return None;
        }
        if self.split()
            && !self
                .device()
                .is_some_and(|d| d.borrow().retains_remote(self.model.borrow().mode))
        {
            return None;
        }
        self.frame()
    }
    fn dispatch_event(&self, event: CandidateEvent) -> bool {
        if self.host.hwnd() == 0
            || self.frame.borrow().is_none()
            || !self.interaction.borrow().accepts(event)
        {
            return false;
        }
        self.dispatch_action(event.action, event.index)
    }
    pub(super) fn dispatch_action(&self, action: CandidateAction, index: usize) -> bool {
        if action == CandidateAction::None || self.destroying.get() {
            return false;
        }
        self.callback
            .as_ref()
            .is_some_and(|cb| cb.action(action, index))
    }
    fn mouse_move(&self, wp: usize, lp: isize) {
        if self.preview.get() {
            self.host.move_drag();
            return;
        }
        // MK_LBUTTON = 1; release outside the nonactivating window may never
        // deliver WM_LBUTTONUP.
        if self.interaction.borrow().has_press() && wp & 1 == 0 {
            self.interaction.borrow_mut().cancel_press();
            self.host.cancel_click();
            self.host.invalidate();
        }
        let Some(frame) = self.interactive_frame() else {
            return;
        };
        if self.device().is_none() || frame.hidden() || frame.style().values.hover_type == 0 {
            return;
        }
        let p = point(lp);
        if !self
            .state
            .borrow_mut()
            .cursor_changed(self.host.screen_point(p))
        {
            return;
        }
        let decision = self
            .interaction
            .borrow_mut()
            .hover(p, self.state.borrow().reversed());
        if self.dispatch_event(decision.event) {
            return;
        }
        if decision.redraw {
            self.host.invalidate();
        }
    }
    fn mouse_up(&self, lp: isize) {
        if self.preview.get() {
            if self.host.end_drag() {
                self.preview_detached.set(false);
                self.reposition_preview();
            }
            return;
        }
        self.host.cancel_click();
        if self.destroying.get()
            || self.device().is_none()
            || (self.split()
                && !self
                    .device()
                    .is_some_and(|d| d.borrow().retains_remote(self.model.borrow().mode)))
        {
            self.interaction.borrow_mut().cancel_press();
            self.host.invalidate();
            return;
        }
        let event = self
            .interaction
            .borrow_mut()
            .release(point(lp), self.state.borrow().reversed());
        if event.action == CandidateAction::Select {
            let window = self.host.hwnd();
            let dispatched = self.dispatch_event(event);
            if window != 0 && self.host.hwnd() == window {
                // The receiver may mutate the native model synchronously even
                // without publishing a replacement frame.
                if dispatched && self.callback.as_ref().is_some_and(|c| !c.composing()) {
                    self.destroy();
                } else {
                    self.host.invalidate();
                }
            }
        } else {
            self.host.invalidate();
        }
    }
    fn mouse_down(&self, lp: isize) {
        if self.preview.get() {
            if self.host.begin_drag() {
                self.preview_detached.set(true);
            }
            return;
        }
        self.interaction.borrow_mut().cancel_press();
        self.host.cancel_click();
        let (Some(frame), Some(device)) = (self.interactive_frame(), self.device()) else {
            return;
        };
        if frame.hidden() || frame.layout().candidates.is_empty() {
            return;
        }
        let reversed = self.state.borrow().reversed();
        let p = point(lp);
        if frame.style().values.click_to_capture {
            let hit = usize::try_from(frame.content().highlighted)
                .ok()
                .and_then(|i| frame.presentation(reversed).hits.get(i))
                .copied()
                .unwrap_or_default();
            let crop = weasel_render::capture_region(
                frame.style(),
                frame.layout(),
                hit,
                p,
                self.host.client_rect(),
                device.borrow().dpi_scale(),
            );
            self.host.capture_rect(crop);
        }
        let event = self
            .interaction
            .borrow_mut()
            .press(frame.revision(), p, reversed);
        if matches!(
            event.action,
            CandidateAction::PreviousPage | CandidateAction::NextPage
        ) {
            self.dispatch_event(event);
            return;
        }
        if self.interaction.borrow().has_press() {
            let window = self.host.hwnd();
            self.host.arm_click(1000);
            if event.action == CandidateAction::Highlight {
                self.dispatch_event(event);
            }
            if window != 0 && self.host.hwnd() == window && self.interaction.borrow().has_press() {
                self.host.invalidate();
            }
        }
    }
    #[allow(
        unsafe_code,
        reason = "WM_DPICHANGED supplies a borrowed RECT during dispatch"
    )]
    pub(super) fn event(&self, event: Event, window: isize, wp: usize, lp: isize) {
        match event {
            Event::Refresh => self.refresh(),
            Event::Paint => self.paint(),
            Event::RemoteFrame => {
                if window == self.host.hwnd() {
                    if self.external_mode() {
                        self.receive_external();
                    } else if self.host.visible() || self.state.borrow().show_requested() {
                        self.paint();
                    }
                }
            }
            Event::Destroy => self.on_destroy(),
            Event::MouseMove => self.mouse_move(wp, lp),
            Event::MouseWheel => {
                if !self.preview.get() && self.interactive_frame().is_some() {
                    let delta = ((wp >> 16) as u16 as i16) as i32;
                    let event = self
                        .interaction
                        .borrow()
                        .scroll(delta, self.state.borrow().reversed());
                    self.dispatch_event(event);
                }
            }
            Event::MouseUp => self.mouse_up(lp),
            Event::MouseDown => self.mouse_down(lp),
            Event::DpiChanged => {
                if loader_lock_held() {
                    return;
                }
                if lp != 0 {
                    // SAFETY: WM_DPICHANGED supplies a RECT valid for the
                    // synchronous window callback. Copy before reentry.
                    let r = unsafe { *(lp as *const RECT) };
                    self.host.apply_dpi_rect(Rect {
                        left: r.left,
                        top: r.top,
                        right: r.right,
                        bottom: r.bottom,
                    });
                }
                if self.painting.get() {
                    self.dpi_pending.set(true);
                } else if let Some(d) = self.device() {
                    let m = self.model.borrow();
                    let mut d = d.borrow_mut();
                    d.set_style(&m.style);
                    d.update_dpi();
                    if !m.style.font_face.is_empty() {
                        d.configure();
                    }
                }
                self.refresh();
            }
            Event::ClickTimer => {
                self.interaction.borrow_mut().end_press_animation();
                self.host.invalidate();
            }
            Event::ClickReleased => {
                self.interaction.borrow_mut().cancel_press();
                self.host.invalidate();
            }
            Event::AutoHideTimer => self.show(SW_HIDE),
            _ => {}
        }
    }
}
