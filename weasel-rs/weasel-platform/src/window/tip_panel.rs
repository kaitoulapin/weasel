//! TSF candidate controller. The HWND callback owns only a Weak reference.
//! No RefCell guard is held while invoking a native callback or dispatching
//! synchronous window messages.
use crate::graphics::{
    ExternalPresenter, independent_remote_mode, new_external_presenter, renderer_owned_mode,
    tip::{TipGraphics, drain_tip_deferred, loader_lock_held},
};
use crate::window::panel::{PanelHost, bridge::PanelDispatch, cursor_location, new_panel_host};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use weasel_core::{
    Style,
    candidate::{
        frame::{
            CandidateFrame, FrameContent, FrameStatus, InteractionState, PointerPoint,
            make_candidate_frame,
        },
        layout::Rect,
    },
};
use weasel_render::PanelState;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNA;

mod external;
mod interaction;
mod lifecycle;
mod presentation;
mod refresh;

#[derive(Default)]
struct Model {
    content: FrameContent,
    status: FrameStatus,
    style: Style,
    mode: u8,
    in_server: bool,
    revision: u64,
}

type Device = Rc<RefCell<Box<TipGraphics>>>;

struct Inner {
    host: Box<PanelHost>,
    callback: cxx::SharedPtr<PanelDispatch>,
    model: RefCell<Model>,
    state: RefCell<PanelState>,
    interaction: RefCell<InteractionState>,
    external: RefCell<Box<ExternalPresenter>>,
    device: RefCell<Option<Device>>,
    frame: RefCell<Option<CandidateFrame>>,
    rendered_revision: Cell<Option<u64>>,
    configured_revision: Cell<Option<u64>>,
    configured_mode: Cell<u8>,
    style_revision: Cell<u64>,
    monitor: Cell<isize>,
    monitor_changed: Cell<bool>,
    parent: Cell<isize>,
    preview: Cell<bool>,
    preview_positioned: Cell<bool>,
    preview_detached: Cell<bool>,
    remote_adjust: Cell<bool>,
    dpi_pending: Cell<bool>,
    painting: Cell<bool>,
    destroying: Cell<bool>,
    release_window: Cell<bool>,
    release_all: Cell<bool>,
}

/// Same-thread RAII guard, including early returns in painting and destruction.
struct Flag<'a>(&'a Cell<bool>);
impl<'a> Flag<'a> {
    fn set(flag: &'a Cell<bool>) -> Self {
        flag.set(true);
        Self(flag)
    }
}
impl Drop for Flag<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

pub struct TipPanel(Rc<Inner>);
pub fn new_tip_panel(callback: cxx::SharedPtr<PanelDispatch>) -> Box<TipPanel> {
    Box::new(TipPanel(Rc::new(Inner {
        host: new_panel_host(),
        callback,
        model: Default::default(),
        state: Default::default(),
        interaction: Default::default(),
        external: RefCell::new(new_external_presenter()),
        device: Default::default(),
        frame: Default::default(),
        rendered_revision: Cell::new(None),
        configured_revision: Cell::new(None),
        configured_mode: Cell::new(0),
        style_revision: Cell::new(0),
        monitor: Cell::new(0),
        monitor_changed: Cell::new(false),
        parent: Cell::new(0),
        preview: Default::default(),
        preview_positioned: Default::default(),
        preview_detached: Default::default(),
        remote_adjust: Default::default(),
        dpi_pending: Default::default(),
        painting: Default::default(),
        destroying: Default::default(),
        release_window: Default::default(),
        release_all: Default::default(),
    })))
}
impl TipPanel {
    pub fn set_content(&self, content: FrameContent, status: FrameStatus) {
        let mut m = self.0.model.borrow_mut();
        m.content = content;
        m.status = status;
        m.revision = m.revision.wrapping_add(1);
    }
    pub fn set_style(&self, style: Style, mode: u8, in_server: bool) {
        let mut m = self.0.model.borrow_mut();
        m.style = style;
        m.mode = mode;
        m.in_server = in_server;
        m.revision = m.revision.wrapping_add(1);
        self.0
            .style_revision
            .set(self.0.style_revision.get().wrapping_add(1));
    }
    pub fn needs_refresh(&self) -> bool {
        self.external_mode()
            || self.0.rendered_revision.get() != Some(self.0.model.borrow().revision)
    }
    pub fn create_panel(&self, parent: isize, preview: bool) -> bool {
        let p = &self.0;
        if loader_lock_held() || p.painting.get() || p.destroying.get() {
            return false;
        }
        drain_tip_deferred();
        p.preview.set(preview);
        if p.host.hwnd() != 0 {
            return true;
        }
        p.parent.set(parent);
        p.preview_positioned.set(false);
        p.preview_detached.set(false);
        p.interaction.borrow_mut().reset_hover();
        let cursor = cursor_location();
        p.state.borrow_mut().set_cursor(if cursor.valid {
            cursor.point
        } else {
            PointerPoint { x: -1, y: -1 }
        });
        let weak = Rc::downgrade(p);
        if !p.host.create_with_handler(
            parent,
            preview,
            Rc::new(move |event, window, wp, lp| {
                if let Some(p) = weak.upgrade() {
                    p.event(event, window, wp, lp);
                }
            }),
        ) {
            return false;
        }
        if p.host.hwnd() != 0 && !p.external_mode() {
            p.configure_device(true);
        }
        p.host.hwnd() != 0
    }
    pub fn destroy_panel(&self) {
        self.0.destroy();
    }
    pub fn release_all(&self) {
        self.0.release_resources();
    }
    pub fn refresh(&self) {
        self.0.refresh();
    }
    pub fn move_to(&self, caret: Rect) {
        self.0.move_to(caret);
    }
    pub fn show_panel(&self, command: i32) {
        self.0.show(command);
    }
    pub fn show_with_timeout(&self, milliseconds: u32) {
        if self.window() != 0 {
            self.0.show(SW_SHOWNA);
            self.0.host.arm_auto_hide(milliseconds);
        }
    }
    pub fn reposition_preview_panel(&self) {
        self.0.reposition_preview();
    }
    pub fn window(&self) -> isize {
        self.0.host.hwnd()
    }
    pub fn shown(&self) -> bool {
        if self.external_mode() {
            self.0.external.borrow().shown()
        } else {
            self.0.host.visible()
        }
    }
    pub fn reversed(&self) -> bool {
        if self.external_mode() {
            self.0.external.borrow().reversed()
        } else {
            self.0.state.borrow().reversed()
        }
    }
    pub fn counting_down_panel(&self) -> bool {
        self.0.host.counting_down()
    }
    pub fn external_mode(&self) -> bool {
        self.0.external_mode()
    }
    pub fn has_frame(&self) -> bool {
        self.0.frame.borrow().is_some()
    }
    pub fn clone_frame(&self) -> Box<CandidateFrame> {
        // Diagnostic/test snapshot; never used on the input/presentation path.
        self.0
            .frame
            .borrow()
            .as_ref()
            .map(|f| Box::new(f.clone()))
            .unwrap_or_else(|| {
                make_candidate_frame(
                    Default::default(),
                    Default::default(),
                    Default::default(),
                    Default::default(),
                    0,
                    1.,
                    false,
                )
            })
    }
}
impl Drop for TipPanel {
    fn drop(&mut self) {
        self.0.destroy();
        self.0.release_resources();
    }
}

impl Inner {
    fn external_mode(&self) -> bool {
        let m = self.model.borrow();
        !self.preview.get() && !m.in_server && renderer_owned_mode(m.mode)
    }
    fn split(&self) -> bool {
        !self.preview.get() && independent_remote_mode(self.model.borrow().mode)
    }
    fn needs_caret(&self) -> bool {
        let m = self.model.borrow();
        !m.in_server && !self.preview.get() && m.status.composing
    }
    fn frame(&self) -> Option<CandidateFrame> {
        self.frame.borrow().clone()
    }
    fn device(&self) -> Option<Device> {
        self.device.borrow().clone()
    }
}
