//! Offscreen differential-test readback; no production caller uses this.
use super::*;
use windows::Win32::Graphics::{
    Direct2D::Common::{D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT},
    Direct2D::{
        D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_CPU_READ, D2D1_BITMAP_OPTIONS_TARGET,
        D2D1_BITMAP_PROPERTIES1, D2D1_MAP_OPTIONS_READ, ID2D1Bitmap1, ID2D1DeviceContext,
        ID2D1Image,
    },
    Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
};

struct RestoreTarget {
    context: ID2D1DeviceContext,
    previous: Option<ID2D1Image>,
}
impl Drop for RestoreTarget {
    fn drop(&mut self) {
        // SAFETY: owning same-thread references; restore the prior target.
        unsafe {
            self.context.SetTarget(self.previous.as_ref());
        }
    }
}
struct Mapping<'a>(&'a ID2D1Bitmap1);
impl Drop for Mapping<'_> {
    fn drop(&mut self) {
        // SAFETY: this guard represents a successful Map.
        unsafe {
            let _ = self.0.Unmap();
        }
    }
}
pub(crate) fn fixture_hash(
    hwnd: isize,
    work: Rect,
    frame: &CandidateFrame,
    reversed: bool,
    hover: i32,
    bar: f32,
) -> u64 {
    let mut device = new_tip_graphics();
    device.set_style(frame.style());
    if !device.attach(hwnd) {
        return 0;
    }
    device.configure();
    let measured = device.build_layout(frame.content(), frame.status(), frame.style(), work);
    if measured != *frame.layout() {
        return 0;
    }
    device.fixture_hash(frame, reversed, hover, bar)
}
impl TipGraphics {
    pub fn fixture_hash(
        &mut self,
        frame: &CandidateFrame,
        reversed: bool,
        hover: i32,
        bar: f32,
    ) -> u64 {
        self.try_fixture_hash(frame, reversed, hover, bar)
            .unwrap_or_default()
    }
    fn try_fixture_hash(
        &mut self,
        frame: &CandidateFrame,
        reversed: bool,
        hover: i32,
        bar: f32,
    ) -> Option<u64> {
        if loader_lock_held() {
            return None;
        }
        let device = self.device.as_mut()?;
        let context = device.window.resources.as_ref()?.context.clone();
        let extent = frame.layout().size;
        let size = D2D_SIZE_U {
            width: u32::try_from(extent.width).ok()?,
            height: u32::try_from(extent.height).ok()?,
        };
        if size.width == 0 || size.height == 0 {
            return None;
        }
        // SAFETY: all resources are owned by the same apartment. The private
        // offscreen bitmap is never installed into an application HWND.
        unsafe {
            let mut properties = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET,
                ..Default::default()
            };
            let target = context.CreateBitmap(size, None, 0, &properties).ok()?;
            properties.bitmapOptions =
                D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW;
            let staging = context.CreateBitmap(size, None, 0, &properties).ok()?;
            let restore = RestoreTarget {
                previous: context.GetTarget().ok(),
                context: context.clone(),
            };
            context.SetTarget(&target);
            if !device.draw(
                frame,
                reversed,
                CandidateFeedback {
                    hover_index: hover,
                    bar_scale: bar,
                    highlighted_override: -1,
                },
            ) {
                return None;
            }
            drop(restore);
            staging.CopyFromBitmap(None, &target, None).ok()?;
            let mapped = staging.Map(D2D1_MAP_OPTIONS_READ).ok()?;
            let _mapping = Mapping(&staging);
            let stride = size.width as usize * 4;
            if mapped.bits.is_null() || (mapped.pitch as usize) < stride {
                return None;
            }
            let mut hash = 14695981039346656037u64;
            for row in 0..size.height as usize {
                let pixels = std::slice::from_raw_parts(
                    mapped.bits.add(row * mapped.pitch as usize),
                    stride,
                );
                for byte in pixels {
                    hash = (hash ^ u64::from(*byte)).wrapping_mul(1099511628211);
                }
            }
            Some(hash)
        }
    }
}
