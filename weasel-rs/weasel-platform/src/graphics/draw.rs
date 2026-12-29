//! Direct2D executes the portable geometry and text scene on the existing
//! UI thread. Every temporary path, bitmap and effect is a COM RAII value.
use super::bridge::{FillSettings, LayoutHandle};
use super::{D2dDrawing, TextGraphics, WindowGraphics, code};
use weasel_core::{
    candidate::layout::Rect,
    candidate::path::{Corners, rounded_path},
    candidate::scene::TextDirection,
};
use windows::{
    Win32::{
        Foundation::E_POINTER,
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
        },
    },
    core::{Error, Interface, Result},
};
use windows_numerics::Vector2;

fn color(value: u32) -> D2D1_COLOR_F {
    let c = |shift: u32| ((value >> shift) & 0xff) as f32 / 255.0;
    D2D1_COLOR_F {
        r: c(0),
        g: c(8),
        b: c(16),
        a: c(24),
    }
}
fn rectangle(r: Rect) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.left as f32,
        top: r.top as f32,
        right: r.right as f32,
        bottom: r.bottom as f32,
    }
}
pub(super) fn path(
    factory: &ID2D1Factory2,
    rect: Rect,
    radius: f32,
    corners: Corners,
) -> Result<ID2D1PathGeometry> {
    let data = rounded_path(rect, radius, corners);
    let point = |p: weasel_core::candidate::path::PathPoint| Vector2 { x: p.x, y: p.y };
    let base: &ID2D1Factory = factory;
    // SAFETY: path and its sink are created on the current UI thread. All
    // path points live until the SDK copies the value.
    unsafe {
        let geometry = base.CreatePathGeometry()?;
        let sink = geometry.Open()?;
        sink.SetFillMode(D2D1_FILL_MODE_WINDING);
        sink.BeginFigure(point(data.start), D2D1_FIGURE_BEGIN_FILLED);
        for segment in data.segments {
            if segment.cubic {
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: point(segment.control_a),
                    point2: point(segment.control_b),
                    point3: point(segment.end),
                });
            } else {
                sink.AddLine(point(segment.end));
            }
        }
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close()?;
        Ok(geometry)
    }
}

/// # Safety
/// The native caller supplies a live ID2D1Factory2 on this thread.
pub unsafe fn create_path(
    address: usize,
    rect: Rect,
    radius: f32,
    corners: Corners,
) -> LayoutHandle {
    let ptr = address as *mut std::ffi::c_void;
    // SAFETY: native caller keeps its ComPtr alive until return.
    let factory = unsafe { ID2D1Factory2::from_raw_borrowed(&ptr) };
    match factory
        .ok_or_else(|| Error::from_hresult(E_POINTER))
        .and_then(|f| path(f, rect, radius, corners))
    {
        Ok(geometry) => LayoutHandle {
            hr: 0,
            address: geometry.into_raw() as usize,
        },
        Err(e) => LayoutHandle {
            hr: e.code().0,
            address: 0,
        },
    }
}

impl D2dDrawing {
    pub(super) fn fill(
        &self,
        rect: Rect,
        value: u32,
        corners: Corners,
        settings: &FillSettings,
    ) -> Result<()> {
        let FillSettings {
            radius,
            shadow,
            shadow_x,
            shadow_y,
            blur_radius,
        } = *settings;
        if value >> 24 == 0 {
            return Ok(());
        }
        let radius = radius.max(0.0);
        // SAFETY: all interfaces belong to the active UI thread and
        // temporary objects remain alive through their drawing calls.
        unsafe {
            self.brush.SetColor(&color(value));
            if !shadow && radius == 0.0 {
                self.context.FillRectangle(&rectangle(rect), &self.brush);
                return Ok(());
            }
            let rect = if shadow {
                Rect {
                    left: rect.left + shadow_x,
                    top: rect.top + shadow_y,
                    right: rect.right + shadow_x,
                    bottom: rect.bottom + shadow_y,
                }
            } else {
                rect
            };
            let geometry = path(&self.d2d_factory, rect, radius, corners)?;
            if shadow {
                let target = self.context.CreateCompatibleRenderTarget(
                    None,
                    None,
                    None,
                    D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE,
                )?;
                target.BeginDraw();
                target.Clear(Some(&D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.0,
                }));
                target.FillGeometry(&geometry, &self.brush, None::<&ID2D1Brush>);
                target.EndDraw(None, None)?;
                let bitmap = target.GetBitmap()?;
                let effect = self.context.CreateEffect(&CLSID_D2D1GaussianBlur)?;
                effect.SetInput(0, &bitmap, true);
                effect.SetValue(
                    D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32,
                    D2D1_PROPERTY_TYPE_FLOAT,
                    &blur_radius.to_ne_bytes(),
                )?;
                let output = effect.GetOutput()?;
                self.context.DrawImage(
                    &output,
                    None,
                    None,
                    D2D1_INTERPOLATION_MODE_LINEAR,
                    D2D1_COMPOSITE_MODE_SOURCE_OVER,
                );
            } else {
                self.context
                    .FillGeometry(&geometry, &self.brush, None::<&ID2D1Brush>);
            }
        }
        Ok(())
    }
    pub(super) fn stroke(
        &self,
        rect: Rect,
        value: u32,
        radius: f32,
        corners: Corners,
        width: f32,
    ) -> Result<()> {
        let geometry = path(&self.d2d_factory, rect, radius, corners)?;
        // SAFETY: owned path and brush share the creating factory/context.
        unsafe {
            self.brush.SetColor(&color(value));
            self.context
                .DrawGeometry(&geometry, &self.brush, width, None::<&ID2D1StrokeStyle>);
        }
        Ok(())
    }
}
impl WindowGraphics {
    pub fn begin_draw(&self) -> bool {
        let Some(window) = &self.resources else {
            return false;
        };
        // SAFETY: native host guards reentrant drawing and pairs EndDraw.
        unsafe {
            window.context.BeginDraw();
            window.context.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));
        }
        true
    }
    pub fn end_draw(&self) -> i32 {
        let Some(window) = &self.resources else {
            return E_POINTER.0;
        };
        // SAFETY: called once for the active draw on the same thread.
        code(unsafe { window.context.EndDraw(None, None) })
    }
    pub fn present(&self) -> i32 {
        let Some(window) = &self.resources else {
            return E_POINTER.0;
        };
        #[cfg(feature = "independent-presenter")]
        {
            code(window.present_composition(1))
        }
        #[cfg(not(feature = "independent-presenter"))]
        {
            // SAFETY: the draw has ended; the swap chain is owned on this thread.
            unsafe {
                window
                    .swap_chain
                    .Present(1, windows::Win32::Graphics::Dxgi::DXGI_PRESENT(0))
                    .0
            }
        }
    }
    pub fn fill_geometry(
        &self,
        rect: Rect,
        value: u32,
        corners: Corners,
        settings: &FillSettings,
    ) -> i32 {
        code(
            self.resources
                .as_ref()
                .ok_or_else(|| Error::from_hresult(E_POINTER))
                .and_then(|w| w.fill(rect, value, corners, settings)),
        )
    }
    pub fn stroke_geometry(
        &self,
        rect: Rect,
        value: u32,
        radius: f32,
        corners: Corners,
        width: f32,
    ) -> i32 {
        code(
            self.resources
                .as_ref()
                .ok_or_else(|| Error::from_hresult(E_POINTER))
                .and_then(|w| w.stroke(rect, value, radius, corners, width)),
        )
    }
    /// # Safety
    /// A live IDWriteTextFormat1 is borrowed from the native projection.
    #[allow(clippy::too_many_arguments, reason = "CXX value-only draw adapter")]
    pub unsafe fn draw_text(
        &self,
        text_owner: &TextGraphics,
        address: usize,
        text: &[u16],
        rect: Rect,
        direction: TextDirection,
        value: u32,
    ) -> i32 {
        let ptr = address as *mut std::ffi::c_void;
        // SAFETY: native ComPtr is live for the synchronous call.
        let Some(format) = (unsafe { IDWriteTextFormat1::from_raw_borrowed(&ptr) }) else {
            return E_POINTER.0;
        };
        let Some(window) = &self.resources else {
            return E_POINTER.0;
        };
        let Some(factory) = text_owner.factory_ref() else {
            return E_POINTER.0;
        };
        code(window.draw_text_layout(factory, format, text, rect, direction, value))
    }
}

impl D2dDrawing {
    pub(super) fn draw_text_layout(
        &self,
        factory: &IDWriteFactory2,
        format: &IDWriteTextFormat1,
        text: &[u16],
        rect: Rect,
        direction: TextDirection,
        value: u32,
    ) -> Result<()> {
        let (layout, origin) =
            super::text::prepare_draw_layout(factory, format, text, rect, direction)?;
        // SAFETY: drawing and text resources belong to the same owner thread.
        unsafe {
            self.brush.SetColor(&color(value));
            let target: &ID2D1RenderTarget = &self.context;
            target.DrawTextLayout(
                origin,
                &layout,
                &self.brush,
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
            );
        }
        Ok(())
    }
}

use super::bridge::{RenderInputs, RenderOutcome, RenderStage};
use weasel_core::{
    Style,
    candidate::scene::{DrawKind, RenderScene, TextRole},
};

struct ActiveDraw {
    context: ID2D1DeviceContext,
    active: bool,
}
impl ActiveDraw {
    fn finish(mut self) -> i32 {
        self.active = false;
        // SAFETY: exactly one EndDraw on the thread which began the draw.
        code(unsafe { self.context.EndDraw(None, None) })
    }
}
impl Drop for ActiveDraw {
    fn drop(&mut self) {
        if self.active {
            // SAFETY: the owned context remains valid during unwinding.
            let _ = unsafe { self.context.EndDraw(None, None) };
        }
    }
}
impl WindowGraphics {
    /// # Safety
    /// Nonzero format addresses borrow live IDWriteTextFormat1 references.
    /// The native host keeps the device, frame and formats alive, defers
    /// reentrant graphics destruction and never calls under the loader lock.
    pub unsafe fn draw_scene(
        &mut self,
        text: &TextGraphics,
        scene: &RenderScene,
        style: &Style,
        inputs: &RenderInputs,
    ) -> RenderOutcome {
        #[cfg(feature = "vello-base")]
        {
            let override_backend = std::env::var_os("WEASEL_RENDER_BACKEND");
            let strict = override_backend.as_ref().is_some_and(|v| v == "vello");
            let requested = super::vello_requested();
            let backend = if strict {
                Some(requested.unwrap_or_default())
            } else if override_backend.is_none() {
                requested
            } else {
                None
            };
            if backend.is_none() {
                if let Err(error) = self.restore_native_presentation() {
                    return RenderOutcome {
                        hr: error.code().0,
                        stage: RenderStage::Begin,
                    };
                }
                self.vello = None;
            }
            if let Some(backend) = backend {
                // SAFETY: same native format lifetime as the D2D path.
                let outcome = unsafe { self.draw_scene_vello(text, scene, style, inputs, backend) };
                if strict
                    || std::env::var_os("WEASEL_RENDER_TEST_DIRECT_PRESENT").is_some()
                    || outcome.hr >= 0
                    || outcome.stage != RenderStage::Begin
                {
                    #[cfg(feature = "independent-presenter")]
                    if outcome.hr >= 0 {
                        self.remote.mark_local_presented();
                    } else {
                        self.remote.invalidate_presentation();
                    }
                    return outcome;
                }
                // Release the failed GPU owner and disable only this preference
                // until frontend configuration is reloaded.
                if let Err(error) = self.restore_native_presentation() {
                    return RenderOutcome {
                        hr: error.code().0,
                        stage: RenderStage::Begin,
                    };
                }
                self.vello = None;
                super::disable_failed_vello(backend);
            }
        }
        // SAFETY: unchanged synchronous lifetime of the borrowed text formats.
        unsafe { self.draw_scene_d2d(text, scene, style, inputs, true) }
    }

    /// # Safety
    /// Same borrowed text formats and apartment ownership as draw_scene.
    pub(super) unsafe fn draw_scene_d2d(
        &mut self,
        text: &TextGraphics,
        scene: &RenderScene,
        style: &Style,
        inputs: &RenderInputs,
        report: bool,
    ) -> RenderOutcome {
        let Some(window) = &self.resources else {
            return RenderOutcome {
                hr: E_POINTER.0,
                stage: RenderStage::Begin,
            };
        };
        #[cfg(feature = "vello-base")]
        let drawing_device = window.drawing_device;
        #[cfg(not(feature = "vello-base"))]
        let _ = report;
        let context = window.context.clone();
        #[cfg(feature = "independent-presenter")]
        self.remote.mark_local();
        if !self.begin_draw() {
            return RenderOutcome {
                hr: E_POINTER.0,
                stage: RenderStage::Begin,
            };
        }
        let guard = ActiveDraw {
            context,
            active: true,
        };
        for command in &scene.commands {
            match command.kind {
                DrawKind::Shadow | DrawKind::Fill => {
                    let settings = FillSettings {
                        radius: command.radius,
                        shadow: command.kind == DrawKind::Shadow,
                        shadow_x: inputs.shadow_x,
                        shadow_y: inputs.shadow_y,
                        blur_radius: inputs.blur_radius,
                    };
                    let _ =
                        self.fill_geometry(command.rect, command.color, command.corners, &settings);
                }
                DrawKind::Stroke => {
                    let _ = self.stroke_geometry(
                        command.rect,
                        command.color,
                        command.radius,
                        command.corners,
                        command.stroke_width as f32,
                    );
                }
                DrawKind::Text => {
                    let address = match command.text_role {
                        TextRole::Preedit => inputs.preedit,
                        TextRole::Label => inputs.label,
                        TextRole::Candidate => inputs.candidate,
                        TextRole::Comment => inputs.comment,
                        _ => inputs.candidate,
                    };
                    if address != 0 {
                        // SAFETY: addresses are borrowed from live native
                        // format projections for the duration of this frame.
                        let _ = unsafe {
                            self.draw_text(
                                text,
                                address,
                                &command.text,
                                command.rect,
                                scene.direction,
                                command.color,
                            )
                        };
                    }
                }
                DrawKind::Icon => {
                    let (icon, changed) = self.icons.resolve(command.icon, style);
                    if changed && let Some(window) = &mut self.resources {
                        window.icon_cache = None;
                    }
                    let _ = self.draw_icon(icon, command.rect);
                }
                _ => {}
            }
        }
        let hr = guard.finish();
        if hr < 0 {
            return RenderOutcome {
                hr,
                stage: RenderStage::End,
            };
        }
        #[cfg(feature = "preview-pixel-test")]
        super::pixel_test::capture(self);
        let hr = self.present();
        #[cfg(feature = "independent-presenter")]
        if hr >= 0 {
            self.remote.mark_local_presented();
        }
        #[cfg(feature = "vello-base")]
        if hr < 0 {
            crate::render_diagnostics::failed(&format!("Direct2D Present HRESULT {hr:#x}"));
        } else if report {
            crate::render_diagnostics::direct2d(drawing_device);
        }
        RenderOutcome {
            hr,
            stage: RenderStage::Present,
        }
    }
}
