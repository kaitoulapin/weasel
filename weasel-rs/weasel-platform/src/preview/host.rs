use super::{PreviewError, config};
use crate::{
    graphics::{
        local::{CandidateRequest, LocalCandidateRenderer},
        set_vello_requested,
    },
    panel::{self, PanelHost, bridge::Event},
    process::Sta,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use weasel_core::{
    Style,
    candidate::{
        frame::{FrameAttribute, FrameContent, FrameRange, FrameStatus, FrameText},
        layout::{Extent, Rect},
    },
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

struct State {
    editor: Cell<HWND>,
    panel: RefCell<Option<Rc<PanelHost>>>,
    renderer: RefCell<LocalCandidateRenderer>,
    style: RefCell<Option<Style>>,
    content: RefCell<FrameContent>,
    status: FrameStatus,
    detached: Cell<bool>,
    positioned: Cell<bool>,
    refreshing: Cell<bool>,
    recovering: Cell<bool>,
}
fn text(s: &str) -> FrameText {
    FrameText {
        text: s.encode_utf16().collect(),
        attributes: vec![],
    }
}
fn model() -> (FrameContent, FrameStatus) {
    let mut preedit = text("小狼毫pei se\u{2038}");
    preedit.attributes.push(FrameAttribute {
        range: FrameRange {
            start: 3,
            end: 9,
            cursor: 9,
        },
        kind: 1,
    });
    (
        FrameContent {
            preedit,
            total_pages: 2,
            candidates: ["配色", "陪", "配", "赔", "培"].map(text).to_vec(),
            labels: ["1", "2", "3", "4", "5"].map(text).to_vec(),
            comments: ["pei se", "pei", "pei", "pei", "pei"].map(text).to_vec(),
            ..Default::default()
        },
        FrameStatus {
            schema_id: "luna_pinyin".encode_utf16().collect(),
            schema_name: "朙月拼音".encode_utf16().collect(),
            composing: true,
            ..Default::default()
        },
    )
}
struct RefreshGuard<'a>(&'a Cell<bool>);
impl Drop for RefreshGuard<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}
impl State {
    fn host(&self) -> Option<Rc<PanelHost>> {
        self.panel.borrow().clone()
    }
    fn close(&self) {
        let panel = self.panel.borrow_mut().take();
        if let Ok(mut graphics) = self.renderer.try_borrow_mut() {
            graphics.clear();
        }
        if let Some(panel) = panel {
            panel.destroy();
        }
    }
    fn ensure_host(self: &Rc<Self>) -> Result<Rc<PanelHost>, PreviewError> {
        if let Some(panel) = self.host() {
            return Ok(panel);
        }
        let panel: Rc<PanelHost> = Rc::from(panel::new_panel_host());
        let state = Rc::downgrade(self);
        if !panel.create_with_handler(
            self.editor.get() as isize,
            true,
            Rc::new(move |event, _, _, lp| {
                if let Some(state) = state.upgrade() {
                    state.handle(event, lp);
                }
            }),
        ) {
            return Err(PreviewError::CreateFailed);
        }
        *self.panel.borrow_mut() = Some(panel.clone());
        self.detached.set(false);
        self.positioned.set(false);
        Ok(panel)
    }
    fn update(self: &Rc<Self>, resolved: config::Resolved) -> Result<Vec<u32>, PreviewError> {
        if self.editor.get().is_null() {
            return Err(PreviewError::ResolveFailed);
        }
        self.recovering.set(false);
        set_vello_requested(resolved.vello, &resolved.gpu);
        let mut content = model().0;
        // Match UI::Update: an unchanged context only refreshes its style.
        let changed = *self.content.borrow() != content;
        let length = resolved.style.values.candidate_abbreviate_length;
        if changed && length > 0 {
            for candidate in &mut content.candidates {
                let length = length as usize;
                if candidate.text.len() > length {
                    let last = *candidate.text.last().unwrap_or(&0);
                    candidate.text.truncate(length - 1);
                    candidate.text.extend("...".encode_utf16());
                    candidate.text.push(last);
                }
            }
        }
        *self.content.borrow_mut() = content;
        *self.style.borrow_mut() = Some(resolved.style);
        self.ensure_host()?;
        self.refresh()?;
        self.sync();
        Ok(resolved.colors)
    }
    fn refresh(&self) -> Result<(), PreviewError> {
        if self.refreshing.replace(true) {
            return Ok(());
        }
        let _guard = RefreshGuard(&self.refreshing);
        let panel = self.host().ok_or(PreviewError::CreateFailed)?;
        let style = self
            .style
            .borrow()
            .clone()
            .ok_or(PreviewError::ResolveFailed)?;
        let client = panel.client_rect();
        let size = self
            .renderer
            .borrow_mut()
            .prepare(CandidateRequest {
                hwnd: panel.hwnd(),
                content: self.content.borrow().clone(),
                status: self.status.clone(),
                style,
                dpi: panel::window_dpi(panel.hwnd()).y,
                work_area: Rect::default(),
                icon_size: panel::icon_size(),
                initial_size: Extent {
                    width: client.right - client.left,
                    height: client.bottom - client.top,
                },
            })
            .map_err(|_| PreviewError::ResolveFailed)?;
        if (size.width != client.right - client.left || size.height != client.bottom - client.top)
            && !panel.resize(size.width, size.height)
        {
            return Err(PreviewError::ResolveFailed);
        }
        self.renderer
            .borrow_mut()
            .resize(size)
            .map_err(|_| PreviewError::ResolveFailed)?;
        if !self.positioned.get() && !self.detached.get() {
            self.reposition();
        }
        panel.invalidate();
        Ok(())
    }
    fn reposition(&self) {
        if self.detached.get() {
            return;
        }
        if let Some(panel) = self.host() {
            let size = self
                .renderer
                .try_borrow()
                .map_or(Extent::default(), |g| g.size());
            if size.width > 0 && size.height > 0 {
                self.positioned
                    .set(panel.reposition_preview(self.editor.get() as isize, size));
            }
        }
    }
    fn sync(&self) {
        let editor = self.editor.get();
        let Some(panel) = self.host() else { return };
        // SAFETY: borrowed editor HWND on this thread; Win32 checks its validity.
        if editor.is_null() || unsafe { IsWindowVisible(editor) == 0 || IsIconic(editor) != 0 } {
            panel.show(SW_HIDE);
        } else {
            self.reposition();
            // SAFETY: the owned panel remains alive during the query.
            if unsafe { IsWindowVisible(panel.hwnd() as HWND) == 0 } {
                panel.show(SW_SHOWNA);
            }
        }
    }
    fn handle(&self, event: Event, lp: isize) {
        match event {
            Event::Paint => {
                let success = self
                    .renderer
                    .try_borrow_mut()
                    .is_ok_and(|mut r| r.present().is_ok());
                if success {
                    self.recovering.set(false);
                } else if !self.refreshing.get() && !self.recovering.replace(true) {
                    if let Ok(mut r) = self.renderer.try_borrow_mut() {
                        r.clear();
                    }
                    if let Some(panel) = self.host() {
                        panel.request_refresh();
                    }
                }
            }
            Event::Refresh => {
                let _ = self.refresh();
            }
            Event::MouseDown => {
                if let Some(panel) = self.host()
                    && panel.begin_drag()
                {
                    self.detached.set(true);
                }
            }
            Event::MouseMove => {
                if let Some(panel) = self.host() {
                    panel.move_drag();
                }
            }
            Event::MouseUp => {
                if let Some(panel) = self.host()
                    && panel.end_drag()
                {
                    self.detached.set(false);
                    self.reposition();
                }
            }
            Event::DpiChanged => {
                if let Some(panel) = self.host() {
                    if lp != 0 {
                        // SAFETY: WM_DPICHANGED supplies an initialized RECT valid during this callback.
                        let r = unsafe { *(lp as *const RECT) };
                        panel.apply_dpi_rect(Rect {
                            left: r.left,
                            top: r.top,
                            right: r.right,
                            bottom: r.bottom,
                        });
                    }
                    let _ = self.refresh();
                }
            }
            Event::Destroy => {
                if let Ok(mut renderer) = self.renderer.try_borrow_mut() {
                    renderer.clear();
                }
            }
            _ => {}
        }
    }
}
pub(super) struct Host {
    state: Rc<State>,
    _apartment: Option<Sta>,
}
impl Host {
    pub fn new(editor: isize, owner: isize) -> Result<Self, PreviewError> {
        if !crate::window::is_current_thread_window(editor) {
            return Err(PreviewError::WrongThread);
        }
        let apartment = match Sta::new() {
            Ok(sta) => Some(sta),
            Err(hr) if hr == 0x80010106u32 as i32 => None,
            Err(_) => return Err(PreviewError::CreateFailed),
        };
        let (_, status) = model();
        let state = Rc::new(State {
            editor: Cell::new(editor as HWND),
            panel: RefCell::new(None),
            renderer: RefCell::new(Default::default()),
            style: RefCell::new(None),
            content: RefCell::new(FrameContent::default()),
            status,
            detached: Cell::new(false),
            positioned: Cell::new(false),
            refreshing: Cell::new(false),
            recovering: Cell::new(false),
        });
        let raw = Rc::into_raw(state.clone()) as usize;
        // SAFETY: the caller owns the editor on this thread. Successful installation holds an Rc until removal.
        unsafe {
            if owner != 0 && IsWindow(owner as HWND) != 0 {
                SetWindowLongPtrW(editor as HWND, GWLP_HWNDPARENT, owner);
            }
            if SetWindowSubclass(editor as HWND, Some(subclass), raw, raw) == 0 {
                drop(Rc::from_raw(raw as *const State));
                return Err(PreviewError::CreateFailed);
            }
        }
        Ok(Self {
            state,
            _apartment: apartment,
        })
    }
    pub fn update(&self, resolved: config::Resolved) -> Result<Vec<u32>, PreviewError> {
        self.state.update(resolved)
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        let editor = self.state.editor.replace(std::ptr::null_mut());
        let raw = Rc::as_ptr(&self.state);
        if !editor.is_null() {
            // SAFETY: removal relinquishes the reference acquired by SetWindowSubclass.
            unsafe {
                if RemoveWindowSubclass(editor, Some(subclass), raw as usize) != 0 {
                    drop(Rc::from_raw(raw));
                }
            }
        }
        self.state.close();
    }
}
unsafe extern "system" fn subclass(
    hwnd: HWND,
    message: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    // SAFETY: the installed subclass owns one Rc; retain another through reentrant messages.
    let state = unsafe {
        let ptr = data as *const State;
        Rc::increment_strong_count(ptr);
        Rc::from_raw(ptr)
    };
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if message == WM_NCDESTROY {
            state.editor.set(std::ptr::null_mut());
            // SAFETY: this HWND removes its own subclass exactly once.
            unsafe {
                if RemoveWindowSubclass(hwnd, Some(subclass), id) != 0 {
                    drop(Rc::from_raw(data as *const State));
                }
            }
            state.close();
        } else if matches!(message, WM_WINDOWPOSCHANGED | WM_SHOWWINDOW | WM_SIZE) {
            state.sync();
        }
    }));
    // SAFETY: forward unchanged message to the next subclass procedure.
    unsafe { DefSubclassProc(hwnd, message, wp, lp) }
}
