//! Opt-in native pixel fixture. Never compiled into normal packages.
use super::*;
use std::cell::RefCell;
type Pixels = (u32, u32, Vec<u8>);
thread_local! { static CAPTURE: RefCell<Option<Option<Pixels>>> = const { RefCell::new(None) }; }
pub fn start() {
    CAPTURE.with(|slot| *slot.borrow_mut() = Some(None));
}
pub fn finish() -> Option<(u32, u32, Vec<u8>)> {
    CAPTURE.with(|slot| slot.borrow_mut().take().flatten())
}
pub(super) fn capture(graphics: &WindowGraphics) {
    if !CAPTURE.with(|slot| slot.borrow().is_some()) {
        return;
    }
    let Some(window) = graphics.resources.as_ref() else {
        return;
    };
    let Some(buffer) = window.buffer.as_ref() else {
        return;
    };
    let result = (|| -> Result<_> {
        // SAFETY: render completed EndDraw; bitmap and context are on this thread.
        unsafe {
            let size = buffer.bitmap.GetPixelSize();
            let properties = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                bitmapOptions: D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..Default::default()
            };
            let staging = window.context.CreateBitmap(size, None, 0, &properties)?;
            staging.CopyFromBitmap(None, &buffer.bitmap, None)?;
            let mapped = staging.Map(D2D1_MAP_OPTIONS_READ)?;
            struct Mapping<'a>(&'a ID2D1Bitmap1);
            impl Drop for Mapping<'_> {
                fn drop(&mut self) {
                    // SAFETY: this guard owns the successful mapping until Unmap.
                    unsafe {
                        let _ = self.0.Unmap();
                    }
                }
            }
            let _mapping = Mapping(&staging);
            let stride = size.width as usize * 4;
            if mapped.bits.is_null() || (mapped.pitch as usize) < stride {
                return Err(Error::from_hresult(E_INVALIDARG));
            }
            let mut data = Vec::with_capacity(stride * size.height as usize);
            for row in 0..size.height as usize {
                data.extend_from_slice(std::slice::from_raw_parts(
                    mapped.bits.add(row * mapped.pitch as usize),
                    stride,
                ));
            }
            Ok((size.width, size.height, data))
        }
    })();
    if let Ok(result) = result {
        CAPTURE.with(|slot| *slot.borrow_mut() = Some(Some(result)));
    }
}
