#![forbid(unsafe_code)]
//! Owner-thread candidate notification host. Unlike a TIP candidate window,
//! server tips do not require an active TSF composition to become visible.
#![deny(unsafe_code)]

use crate::{
    graphics::{
        self,
        bridge::{RemoteDrawRequest, RemoteFrameState},
        local::{CandidateRequest, LocalCandidateRenderer},
    },
    panel::{self, PanelHost, bridge::Event},
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use weasel_core::{
    Style,
    candidate::{
        frame::{FrameContent, FrameStatus},
        layout::{Extent, Rect},
        position::PanelPositionInput,
    },
};
use weasel_render::{MoveDecision, MoveInput, PanelState};
use windows_sys::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_SHOWNA};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NoticeModel {
    pub style: Style,
    pub status: FrameStatus,
    pub content: FrameContent,
    pub mode: u8,
}

struct State {
    panel: Rc<PanelHost>,
    graphics: RefCell<LocalCandidateRenderer>,
    position: RefCell<PanelState>,
    model: RefCell<Option<NoticeModel>>,
    showing: Cell<bool>,
    busy: Cell<bool>,
    recovery: Cell<bool>,
}
struct Busy<'a>(&'a Cell<bool>);
impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

impl State {
    fn refresh(&self) -> bool {
        if self.busy.replace(true) {
            return false;
        }
        let _busy = Busy(&self.busy);
        let Some(model) = self.model.borrow().clone() else {
            return false;
        };
        let input = self.position.borrow().anchor_rect();
        let work = panel::monitor_area(input).work;
        let client = self.panel.client_rect();
        let initial_size = Extent {
            width: client.right - client.left,
            height: client.bottom - client.top,
        };
        let fullscreen = (3..=5).contains(&model.style.values.layout_type);
        let prepared = self
            .graphics
            .borrow_mut()
            .prepare_server(CandidateRequest {
                hwnd: self.panel.hwnd(),
                content: model.content,
                status: model.status,
                style: model.style,
                dpi: panel::window_dpi(self.panel.hwnd()).y,
                work_area: if fullscreen { work } else { Rect::default() },
                icon_size: panel::icon_size(),
                initial_size,
            })
            .is_ok();
        if prepared {
            self.paint_locked(false)
        } else {
            false
        }
    }
    fn paint(&self, adjust: bool) -> bool {
        if self.busy.replace(true) {
            return false;
        }
        let _busy = Busy(&self.busy);
        self.paint_locked(adjust)
    }
    fn paint_locked(&self, adjust: bool) -> bool {
        let mode = self.model.borrow().as_ref().map_or(0, |m| m.mode);
        let pos = self.position.borrow();
        let anchor = pos.anchor_rect();
        let work = panel::monitor_area(anchor).work;
        let (size, placement, request, remote) = {
            let mut renderer = self.graphics.borrow_mut();
            let Some(frame) = renderer.frame() else {
                return false;
            };
            let size = frame.layout().size;
            let dpi = panel::window_dpi(self.panel.hwnd()).y;
            let Some(placement) = renderer.position(&PanelPositionInput {
                caret: pos.input_rect(),
                work_area: work,
                window: size,
                dpi_scale: dpi / 96.0,
                adjust,
                sticky: pos.sticky(),
                reversed: pos.reversed(),
            }) else {
                return false;
            };
            let request = RemoteDrawRequest {
                hwnd: self.panel.hwnd(),
                anchor,
                work,
                dpi: dpi as u32,
                mode,
                reversed: placement.reversed,
                hover: -1,
                bar_scale: 1.0,
                highlighted_override: -1,
            };
            let remote = if graphics::independent_remote_mode(mode) {
                renderer.prepare_remote(request)
            } else {
                RemoteFrameState::Inactive
            };
            (size, placement, request, remote)
        };
        drop(pos);
        if remote == RemoteFrameState::Pending {
            return false;
        }
        if graphics::strict_remote_mode(mode) && remote != RemoteFrameState::Ready {
            self.graphics.borrow_mut().clear_remote();
            return false;
        }
        let client = self.panel.client_rect();
        if (size.width != client.right - client.left || size.height != client.bottom - client.top)
            && !self.panel.resize(size.width, size.height)
        {
            return false;
        }
        if !self
            .panel
            .place(placement.origin.x, placement.origin.y, false)
        {
            return false;
        }
        let success = {
            let mut renderer = self.graphics.borrow_mut();
            if renderer.resize(size).is_err() {
                return false;
            }
            if remote == RemoteFrameState::Ready && renderer.present_remote(request) {
                true
            } else if graphics::strict_remote_mode(mode) {
                renderer.clear_remote();
                false
            } else {
                renderer.present_reversed(placement.reversed).is_ok()
            }
        };
        if success {
            self.position.borrow_mut().positioned(
                placement.sticky,
                placement.reversed,
                placement.origin.y,
            );
            self.recovery.set(false);
            if self.showing.get() {
                self.panel.show(SW_SHOWNA);
            }
        }
        success
    }
    fn hide(&self) {
        self.showing.set(false);
        self.panel.show(SW_HIDE);
        if let Ok(mut graphics) = self.graphics.try_borrow_mut() {
            graphics.hide_remote();
        }
    }
    fn event(&self, event: Event) {
        match event {
            Event::Paint | Event::RemoteFrame => {
                if !self.paint(false)
                    && !self.busy.get()
                    && !self.recovery.replace(true)
                    && self
                        .model
                        .borrow()
                        .as_ref()
                        .is_some_and(|m| !graphics::independent_remote_mode(m.mode))
                {
                    self.graphics.borrow_mut().clear();
                    self.panel.request_refresh();
                }
            }
            Event::Refresh | Event::DpiChanged => {
                let _ = self.refresh();
            }
            Event::AutoHideTimer => self.hide(),
            Event::Destroy => {
                if let Ok(mut graphics) = self.graphics.try_borrow_mut() {
                    graphics.clear();
                }
            }
            _ => {}
        }
    }
}

/// Owns one popup and its graphics resources on the creating thread.
pub struct NoticeWindow(Rc<State>);
impl NoticeWindow {
    pub fn new(parent: isize) -> std::io::Result<Self> {
        let panel: Rc<PanelHost> = Rc::from(panel::new_panel_host());
        let state = Rc::new(State {
            panel,
            graphics: RefCell::default(),
            position: RefCell::default(),
            model: RefCell::default(),
            showing: Cell::new(false),
            busy: Cell::new(false),
            recovery: Cell::new(false),
        });
        let weak = Rc::downgrade(&state);
        if !state.panel.create_with_handler(
            parent,
            false,
            Rc::new(move |event, _, _, _| {
                if let Some(state) = weak.upgrade() {
                    state.event(event);
                }
            }),
        ) {
            return Err(std::io::Error::other("notification window creation failed"));
        }
        Ok(Self(state))
    }
    pub fn update(&self, model: NoticeModel) -> bool {
        if self.0.model.borrow().as_ref() == Some(&model)
            && self.0.graphics.borrow().frame().is_some()
        {
            return true;
        }
        *self.0.model.borrow_mut() = Some(model);
        self.0.recovery.set(false);
        self.0.refresh()
    }
    pub fn show_with_timeout(&self, timeout: u32) {
        self.0.showing.set(true);
        self.0.panel.arm_auto_hide(timeout);
        let _ = self.0.paint(false);
    }
    pub fn hide(&self) {
        self.0.hide();
    }
    pub fn counting_down(&self) -> bool {
        self.0.panel.counting_down()
    }
    pub fn move_to(&self, caret: Rect) {
        let icon = self
            .0
            .graphics
            .borrow()
            .frame()
            .is_some_and(|frame| frame.layout().show_status_icon);
        let (empty, follow) = self.0.model.borrow().as_ref().map_or((true, false), |m| {
            let empty = m.content.preedit.text.is_empty()
                && m.content.auxiliary.text.is_empty()
                && m.content.candidates.is_empty();
            (
                empty,
                m.style.values.ascii_tip_follow_cursor && empty && !m.status.composing && icon,
            )
        });
        let cursor = follow
            .then(panel::cursor_location)
            .filter(|c| c.valid)
            .map(|c| c.point);
        let decision = self.0.position.borrow_mut().move_to(MoveInput {
            caret,
            content_empty: empty,
            follow_cursor: follow,
            show_status_icon: icon,
            cursor,
            icon_size: if follow { panel::icon_size() } else { 0 },
        });
        if decision != MoveDecision::Ignore && self.0.showing.get() {
            let _ = self.0.paint(true);
        }
    }
    pub fn hwnd(&self) -> isize {
        self.0.panel.hwnd()
    }
}
impl Drop for NoticeWindow {
    fn drop(&mut self) {
        self.0.panel.clear_timers();
        self.0.graphics.borrow_mut().clear();
        self.0.panel.destroy();
    }
}
