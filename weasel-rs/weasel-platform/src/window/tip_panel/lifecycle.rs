//! Window and graphics lifetimes; no borrowed state spans Win32 dispatch.
use super::{Device, Flag, Inner};
use crate::graphics::{
    bridge::RecoveryStage,
    independent_remote_mode,
    tip::{drain_tip_deferred, loader_lock_held, new_tip_graphics, reset_tip_shared},
};
use std::{cell::RefCell, rc::Rc};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;
impl Inner {
    pub(super) fn ensure_device(&self) -> Device {
        if let Some(d) = self.device() {
            return d;
        }
        let d = Rc::new(RefCell::new(new_tip_graphics()));
        *self.device.borrow_mut() = Some(d.clone());
        self.configured_revision.set(None);
        d
    }
    pub(super) fn configure_device(&self, force: bool) -> Device {
        let d = self.ensure_device();
        let m = self.model.borrow();
        let mut device = d.borrow_mut();
        if independent_remote_mode(self.configured_mode.get()) && !independent_remote_mode(m.mode) {
            device.hide_remote();
        }
        let changed = self.configured_revision.get() != Some(self.style_revision.get());
        if changed {
            device.set_style(&m.style);
        }
        device.attach(self.host.hwnd());
        if !m.style.font_face.is_empty()
            && (force || changed || !device.has_font() || self.dpi_pending.get())
        {
            device.configure();
        }
        self.dpi_pending.set(false);
        self.configured_mode.set(m.mode);
        self.configured_revision
            .set(Some(self.style_revision.get()));
        let hr = device.device_status();
        if hr != 0 {
            device.recover(RecoveryStage::Refresh, hr);
        }
        drop(device);
        d
    }
    pub(super) fn show(&self, command: i32) {
        if loader_lock_held() {
            return;
        }
        if command == SW_HIDE {
            self.external.borrow_mut().hide();
            self.state.borrow_mut().cancel_show();
            if self.split() {
                self.interaction.borrow_mut().unpresented();
            } else {
                self.interaction.borrow_mut().cancel_press();
            }
            self.host.cancel_click();
            self.host.show(SW_HIDE);
            if let Some(d) = self.device() {
                d.borrow_mut().hide_remote();
            }
            return;
        }
        if self.external_mode() {
            self.state.borrow_mut().request_show();
            self.host.show(SW_HIDE);
            self.submit_external();
            return;
        }
        if let Some(d) = self.device() {
            let mut d = d.borrow_mut();
            if !d.has_window() {
                d.attach(self.host.hwnd());
                if !self.model.borrow().style.font_face.is_empty() {
                    d.configure();
                }
            }
        }
        if self.needs_caret() {
            self.state.borrow_mut().request_show();
            if !self.state.borrow().first_presented() {
                self.paint();
                return;
            }
        }
        self.host.show(command);
    }
    pub(super) fn destroy(&self) {
        if self.destroying.get() {
            return;
        }
        let _guard = Flag::set(&self.destroying);
        self.external.borrow_mut().hide();
        self.host.clear_timers();
        if self.painting.get() {
            self.release_window.set(true);
        } else if let Some(d) = self.device() {
            if loader_lock_held() {
                self.device.borrow_mut().take();
            } else {
                d.borrow_mut().release_window();
            }
        }
        self.host.destroy();
    }
    pub(super) fn release_resources(&self) {
        self.external.borrow_mut().hide();
        self.host.clear_timers();
        if self.painting.get() {
            self.release_all.set(true);
            return;
        }
        let device = self.device.borrow_mut().take();
        self.configured_revision.set(None);
        if let Some(d) = device {
            if !loader_lock_held() {
                d.borrow_mut().release_window();
                reset_tip_shared();
            }
            drop(d);
        }
        drain_tip_deferred();
    }
    pub(super) fn on_destroy(&self) {
        self.external.borrow_mut().hide();
        self.remote_adjust.set(false);
        self.dpi_pending.set(false);
        self.frame.borrow_mut().take();
        self.rendered_revision.set(None);
        self.interaction.borrow_mut().reset();
        self.state.borrow_mut().reset_window();
    }
    pub(super) fn reposition_preview(&self) {
        if self.host.hwnd() == 0
            || !self.preview.get()
            || self.preview_detached.get()
            || self.parent.get() == 0
        {
            return;
        }
        if let Some(f) = self.frame() {
            self.preview_positioned.set(
                self.host
                    .reposition_preview(self.parent.get(), f.layout().size),
            );
        }
    }
}
