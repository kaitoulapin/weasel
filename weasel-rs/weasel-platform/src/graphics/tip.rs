//! Native TSF graphics owner. Unlike the legacy C++ adapter, the drawing and
//! measurement paths use the owning Rust COM interfaces throughout.
use super::{
    SharedGraphics, TextGraphics, WindowGraphics,
    bridge::{
        LayoutSettings, RecoveryPlan, RecoveryStage, RemoteDrawRequest, RemoteFrameState,
        RenderInputs, RenderOutcome, RenderStage,
    },
    code, new_text_graphics, new_window_graphics, recovery_plan,
};
use crate::panel::{icon_size, window_dpi};
use std::{
    cell::{Cell, RefCell},
    marker::PhantomData,
    mem::ManuallyDrop,
    ptr::null_mut,
};
use weasel_core::{
    Style,
    candidate::{
        chrome::FontSizes,
        frame::{CandidateFeedback, CandidateFrame, FrameContent, FrameLayout, FrameStatus},
        layout::{Extent, Rect},
        scene::build_render_scene_with_highlight,
    },
};
use windows::Win32::{
    Foundation::E_UNEXPECTED,
    Graphics::{
        Direct2D::ID2D1Factory2, Direct3D11::ID3D11Device, Dxgi::DXGI_ERROR_DEVICE_REMOVED,
    },
};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    UI::WindowsAndMessaging::GetClientRect,
};

#[cfg(all(feature = "native-layout-fixture", not(test)))]
pub(crate) mod fixture;

thread_local! {
    // This thread-local value has no COM destructor. Normal full teardown
    // resets the resources; thread/DLL detach cannot release DXGI.
    static SHARED: RefCell<ManuallyDrop<SharedGraphics>> = const { RefCell::new(ManuallyDrop::new(SharedGraphics { resources: None, _thread: PhantomData })) };
    static DEFERRED: Cell<*mut Device> = const { Cell::new(null_mut()) };
    static ICON_SIZE: Cell<Option<i32>> = const { Cell::new(None) };
}

pub(crate) fn loader_lock_held() -> bool {
    #[cfg(not(test))]
    return crate::graphics::bridge::loader_lock_held();
    #[cfg(test)]
    false
}

// Retain the legacy TSF debugger diagnostics on exceptional graphics paths.
fn report_failure(stage: &str, hr: i32) {
    if loader_lock_held() {
        return;
    }
    let message: Vec<u16> = format!(
        "[weasel-tsf] candidate graphics {stage}: HRESULT=0x{:08X}\n",
        hr as u32
    )
    .encode_utf16()
    .chain([0])
    .collect();
    // SAFETY: the terminated buffer remains live for the synchronous debugger call.
    unsafe { windows_sys::Win32::System::Diagnostics::Debug::OutputDebugStringW(message.as_ptr()) };
}

fn shared<R>(f: impl FnOnce(&mut SharedGraphics) -> R) -> Option<R> {
    if loader_lock_held() {
        return None;
    }
    SHARED
        .try_with(|slot| slot.try_borrow_mut().ok().map(|mut value| f(&mut value)))
        .ok()
        .flatten()
}

pub fn reset_tip_shared() {
    let _ = shared(SharedGraphics::reset);
}

pub fn drain_tip_deferred() {
    if loader_lock_held() {
        return;
    }
    let _ = DEFERRED.try_with(|head| {
        loop {
            let raw = head.get();
            if raw.is_null() {
                break;
            }
            // SAFETY: the TLS list owns every Box; only this thread can
            // change its links. Detach before running any COM destructor.
            let mut device = unsafe { Box::from_raw(raw) };
            head.set(std::mem::replace(&mut device.next, null_mut()));
            drop(device);
        }
    });
}

fn defer(device: Box<Device>) {
    let raw = Box::into_raw(device);
    // If TLS is already unavailable during thread detach, deliberately
    // retain the allocation rather than enter an unsafe COM destructor.
    let _ = DEFERRED.try_with(|head| {
        // SAFETY: raw is the unique moved Box, and head is thread-local.
        unsafe {
            (*raw).next = head.replace(raw);
        }
    });
}

struct Device {
    // Release window resources before text and the retained factories.
    window: Box<WindowGraphics>,
    text: Box<TextGraphics>,
    direct3d: Option<ID3D11Device>,
    factory: Option<ID2D1Factory2>,
    style: Style,
    hwnd: isize,
    dpi: f32,
    next: *mut Device,
}

impl Device {
    fn new() -> Self {
        Self {
            window: new_window_graphics(),
            text: new_text_graphics(),
            direct3d: None,
            factory: None,
            style: Style::default(),
            hwnd: 0,
            dpi: 96.0,
            next: null_mut(),
        }
    }

    fn scale(&self) -> f32 {
        self.dpi / 96.0
    }

    fn set_style(&mut self, style: &Style) {
        if self.style != *style {
            self.style = style.clone();
        }
    }

    fn update_dpi(&mut self) {
        let dpi = window_dpi(self.hwnd).y;
        if self.dpi != dpi {
            self.dpi = dpi;
            self.text.clear_cache();
        }
    }

    fn is_ready(&self) -> bool {
        self.window
            .resources
            .as_ref()
            .is_some_and(|r| r.buffer.is_some())
    }

    fn client_size(&self) -> Extent {
        let mut r = RECT::default();
        // SAFETY: Win32 validates the same-thread borrowed HWND and writes
        // the initialized stack rectangle. A failed query leaves it empty.
        unsafe {
            GetClientRect(self.hwnd as HWND, &mut r);
        }
        Extent {
            width: r.right - r.left,
            height: r.bottom - r.top,
        }
    }

    fn ensure_formats(&mut self) {
        if self.style.font_face.is_empty() || self.style.values.font_point <= 0 {
            return;
        }
        self.text.configure_fonts(
            &self.style,
            &self.style,
            FontSizes {
                candidate: self.style.values.font_point,
                label: self.style.values.label_font_point,
                comment: self.style.values.comment_font_point,
            },
            self.dpi / 72.0,
        );
    }

    fn initialize(&mut self) -> i32 {
        if loader_lock_held() {
            return E_UNEXPECTED.0;
        }
        self.window.clear();
        let size = self.client_size();
        shared(|s| {
            let hr = s.ensure();
            if hr < 0 {
                return hr;
            }
            let Some(resources) = s.resources.as_ref() else {
                return E_UNEXPECTED.0;
            };
            self.direct3d = Some(resources.direct3d.clone());
            self.factory = Some(resources.d2d_factory.clone());
            self.text.set_factory(s);
            if size.width <= 0 || size.height <= 0 {
                return 0;
            }
            self.window.rebuild(
                s,
                self.hwnd,
                size.width as u32,
                size.height as u32,
                self.style.values.antialias_mode,
            )
        })
        .unwrap_or(E_UNEXPECTED.0)
    }

    fn status(&self) -> i32 {
        self.direct3d
            .as_ref()
            .map_or(DXGI_ERROR_DEVICE_REMOVED.0, |device| {
                // SAFETY: the same-thread device owns this COM reference.
                code(unsafe { device.GetDeviceRemovedReason() })
            })
    }

    fn recover(&mut self, stage: RecoveryStage, hr: i32) {
        if loader_lock_held() {
            return;
        }
        report_failure(
            match stage {
                RecoveryStage::Refresh => "refresh",
                RecoveryStage::BeforeDraw => "before draw",
                RecoveryStage::Resize => "resize",
                RecoveryStage::DrawEnd => "end draw",
                RecoveryStage::Present => "present",
                _ => "recovery",
            },
            hr,
        );
        let plan = recovery_plan(stage, hr, self.window.resources.is_some());
        if matches!(
            plan,
            RecoveryPlan::ResetShared | RecoveryPlan::ResetAndRebuild
        ) {
            reset_tip_shared();
        }
        if matches!(plan, RecoveryPlan::Rebuild | RecoveryPlan::ResetAndRebuild) {
            let _ = self.initialize();
        }
    }

    fn build_layout(
        &mut self,
        content: &FrameContent,
        status: &FrameStatus,
        style: &Style,
        area: Rect,
    ) -> FrameLayout {
        let icon_size = ICON_SIZE.with(|s| {
            if let Some(size) = s.get() {
                size
            } else {
                let size = icon_size();
                s.set(Some(size));
                size
            }
        });
        self.text.build_layout_owned(
            content,
            status,
            style,
            &self.style,
            &LayoutSettings {
                work_area: area,
                factory: 0,
                dpi_font: self.dpi / 72.0,
                dpi_layout: self.scale(),
                icon_size,
            },
            self.factory.as_ref(),
        )
    }

    fn draw(
        &mut self,
        frame: &CandidateFrame,
        reversed: bool,
        feedback: CandidateFeedback,
    ) -> bool {
        if loader_lock_held() {
            return false;
        }
        if !self.is_ready() {
            let _ = self.initialize();
            if !self.is_ready() {
                return false;
            }
        }
        let status = self.status();
        if status < 0 {
            self.recover(RecoveryStage::BeforeDraw, status);
            if !self.is_ready() {
                return false;
            }
        }
        let scene = build_render_scene_with_highlight(
            frame,
            reversed,
            feedback.hover_index,
            feedback.bar_scale,
            feedback.highlighted_override,
        );
        let formats = self.text.active_handles();
        let v = &self.style.values;
        let scale = self.scale();
        let inputs = RenderInputs {
            preedit: formats.preedit,
            candidate: formats.candidate,
            label: formats.label,
            comment: formats.comment,
            shadow_x: (scale * v.shadow_offset_x as f32) as i32,
            shadow_y: (scale * v.shadow_offset_y as f32) as i32,
            blur_radius: scale * v.shadow_radius as f32,
        };
        // SAFETY: all projected format addresses are borrowed from the live
        // text owner for this synchronous draw. No COM pointer crosses CXX.
        let RenderOutcome { hr, stage } = unsafe {
            self.window
                .draw_scene(&self.text, &scene, frame.style(), &inputs)
        };
        if hr < 0 {
            if stage != RenderStage::Begin {
                self.recover(
                    if stage == RenderStage::End {
                        RecoveryStage::DrawEnd
                    } else {
                        RecoveryStage::Present
                    },
                    hr,
                );
            }
            return false;
        }
        true
    }
}

/// Owns one TSF graphics instance. Destruction may be requested in DllMain;
/// in that case the already allocated device is parked, not dropped.
pub struct TipGraphics {
    device: Option<Box<Device>>,
}

pub fn new_tip_graphics() -> Box<TipGraphics> {
    drain_tip_deferred();
    let _ = shared(|s| s.ensure());
    Box::new(TipGraphics {
        device: Some(Box::new(Device::new())),
    })
}

impl TipGraphics {
    pub fn ready(&self) -> bool {
        self.device.as_ref().is_some_and(|d| d.is_ready())
    }
    pub fn has_window(&self) -> bool {
        self.device
            .as_ref()
            .is_some_and(|d| d.window.resources.is_some())
    }
    pub fn has_font(&self) -> bool {
        self.device
            .as_ref()
            .is_some_and(|d| d.text.active_format(1).is_some())
    }
    pub fn dpi_scale(&self) -> f32 {
        self.device.as_ref().map_or(1.0, |d| d.scale())
    }
    pub fn set_style(&mut self, style: &Style) {
        if let Some(d) = &mut self.device {
            d.set_style(style);
        }
    }
    pub fn attach(&mut self, hwnd: isize) -> bool {
        if loader_lock_held() || !crate::window::is_current_thread_window(hwnd) {
            return false;
        }
        let Some(d) = self.device.as_mut() else {
            return false;
        };
        if d.hwnd == hwnd && d.is_ready() {
            d.update_dpi();
            return true;
        }
        d.hwnd = hwnd;
        d.update_dpi();
        let hr = d.initialize();
        if hr < 0 {
            report_failure("attach", hr);
        }
        hr >= 0
    }
    pub fn update_dpi(&mut self) {
        if !loader_lock_held()
            && let Some(d) = &mut self.device
        {
            d.update_dpi();
        }
    }
    pub fn configure(&mut self) {
        if loader_lock_held() {
            return;
        }
        let Some(d) = self.device.as_mut() else {
            return;
        };
        if let Some(hr) = shared(|s| {
            let hr = s.ensure();
            if hr >= 0 {
                d.text.set_factory(s);
            }
            hr
        }) && hr >= 0
        {
            d.ensure_formats();
        }
    }
    pub fn release_window(&mut self) {
        if loader_lock_held() {
            if let Some(d) = self.device.take() {
                defer(d);
            }
        } else if let Some(d) = &mut self.device {
            d.window.clear();
            d.hwnd = 0;
        }
    }
    pub fn device_status(&self) -> i32 {
        self.device.as_ref().map_or(E_UNEXPECTED.0, |d| d.status())
    }
    pub fn recover(&mut self, stage: RecoveryStage, hr: i32) {
        if let Some(d) = &mut self.device {
            d.recover(stage, hr);
        }
    }
    pub fn resize(&mut self, width: i32, height: i32) -> bool {
        if width <= 0 || height <= 0 || loader_lock_held() {
            return false;
        }
        let Some(d) = self.device.as_mut() else {
            return false;
        };
        if !d.is_ready() {
            let _ = d.initialize();
            return d.is_ready();
        }
        let hr = d.window.resize(width as u32, height as u32);
        if hr < 0 {
            d.recover(RecoveryStage::Resize, hr);
        }
        d.is_ready()
    }
    pub fn build_layout(
        &mut self,
        content: &FrameContent,
        status: &FrameStatus,
        style: &Style,
        area: Rect,
    ) -> FrameLayout {
        if loader_lock_held() {
            return FrameLayout::default();
        }
        self.device.as_mut().map_or_else(FrameLayout::default, |d| {
            d.build_layout(content, status, style, area)
        })
    }
    pub fn draw_frame(
        &mut self,
        frame: &CandidateFrame,
        reversed: bool,
        hover: i32,
        bar: f32,
        highlighted_override: i32,
    ) -> bool {
        self.device.as_mut().is_some_and(|d| {
            d.draw(
                frame,
                reversed,
                CandidateFeedback {
                    hover_index: hover,
                    bar_scale: bar,
                    highlighted_override,
                },
            )
        })
    }
    pub fn prepare_remote(
        &mut self,
        frame: &CandidateFrame,
        mut request: RemoteDrawRequest,
    ) -> RemoteFrameState {
        if loader_lock_held() {
            return RemoteFrameState::Inactive;
        }
        self.device
            .as_mut()
            .map_or(RemoteFrameState::Inactive, |d| {
                request.hwnd = d.hwnd;
                request.dpi = d.dpi as u32;
                d.window.prepare_remote_frame(frame, request)
            })
    }
    pub fn present_remote(
        &mut self,
        frame: &CandidateFrame,
        mut request: RemoteDrawRequest,
    ) -> bool {
        if loader_lock_held() {
            return false;
        }
        self.device.as_mut().is_some_and(|d| {
            request.hwnd = d.hwnd;
            request.dpi = d.dpi as u32;
            d.window.remote_frame(frame, request)
        })
    }
    pub fn retains_remote(&self, mode: u8) -> bool {
        self.device
            .as_ref()
            .is_some_and(|d| d.window.remote_retains_frame(mode))
    }
    pub fn hide_remote(&mut self) {
        if !loader_lock_held()
            && let Some(d) = &mut self.device
        {
            d.window.remote_hide();
        }
    }
    pub fn clear_remote(&mut self) {
        if !loader_lock_held()
            && let Some(d) = &mut self.device
        {
            d.window.remote_clear();
        }
    }
}
impl Drop for TipGraphics {
    fn drop(&mut self) {
        if let Some(d) = self.device.take() {
            if loader_lock_held() {
                defer(d);
            } else {
                drop(d);
            }
        }
    }
}
