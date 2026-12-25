//! WIC conversion of existing status icons. The caller still owns HICON;
//! GetIconInfo transfers two temporary HBITMAPs, tied to this RAII guard.
use super::{WindowGraphics, WindowResources, code};
use weasel_core::candidate_layout::Rect;
use windows::{
    Win32::{
        Foundation::{E_INVALIDARG, E_POINTER, S_FALSE},
        Graphics::{
            Direct2D::{
                Common::D2D_RECT_F, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, ID2D1Bitmap1,
                ID2D1RenderTarget,
            },
            Gdi::{DeleteObject, HBITMAP, HGDIOBJ, HPALETTE},
            Imaging::*,
        },
        UI::WindowsAndMessaging::{GetIconInfo, HICON, ICONINFO},
    },
    core::{Error, Result},
};
struct OwnedIconInfo(ICONINFO);
impl Drop for OwnedIconInfo {
    fn drop(&mut self) {
        for bitmap in [self.0.hbmColor, self.0.hbmMask] {
            if !bitmap.is_invalid() {
                // SAFETY: GetIconInfo returned independent caller-owned GDI bitmaps.
                unsafe {
                    let _ = DeleteObject(HGDIOBJ(bitmap.0));
                }
            }
        }
    }
}
impl OwnedIconInfo {
    fn bitmap(&self) -> HBITMAP {
        if !self.0.hbmColor.is_invalid() {
            self.0.hbmColor
        } else {
            self.0.hbmMask
        }
    }
}

impl WindowResources {
    fn icon_bitmap(&self, icon: HICON) -> Result<ID2D1Bitmap1> {
        let mut info = OwnedIconInfo(ICONINFO::default());
        // SAFETY: HICON is borrowed from a live native icon slot, and
        // the two returned HBITMAPs are destroyed by the local guard.
        unsafe {
            GetIconInfo(icon, &mut info.0)?;
            let bitmap = info.bitmap();
            if bitmap.is_invalid() {
                return Err(Error::from_hresult(E_INVALIDARG));
            }
            let bitmap = self.imaging_factory.CreateBitmapFromHBITMAP(
                bitmap,
                HPALETTE::default(),
                WICBitmapUseAlpha,
            )?;
            let converted = self.imaging_factory.CreateFormatConverter()?;
            converted.Initialize(
                &bitmap,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None::<&IWICPalette>,
                0.0,
                WICBitmapPaletteTypeMedianCut,
            )?;
            self.context.CreateBitmapFromWicBitmap(&converted, None)
        }
    }
    fn draw_icon(&mut self, address: isize, rect: Rect) -> Result<()> {
        if self
            .icon_cache
            .as_ref()
            .is_none_or(|(key, _)| *key != address)
        {
            let bitmap = self.icon_bitmap(HICON(address as *mut _))?;
            self.icon_cache = Some((address, bitmap));
        }
        let Some((_, bitmap)) = &self.icon_cache else {
            return Err(Error::from_hresult(E_POINTER));
        };
        let dest = D2D_RECT_F {
            left: rect.left as f32,
            top: rect.top as f32,
            right: rect.right as f32,
            bottom: rect.bottom as f32,
        };
        let target: &ID2D1RenderTarget = &self.context;
        // SAFETY: bitmap and render target belong to the same device and UI thread.
        unsafe {
            target.DrawBitmap(
                bitmap,
                Some(&dest),
                1.0,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
        }
        Ok(())
    }
}
impl WindowGraphics {
    pub fn draw_icon(&mut self, icon: isize, rect: Rect) -> i32 {
        if icon == 0 {
            return S_FALSE.0;
        }
        code(
            self.resources
                .as_mut()
                .ok_or_else(|| Error::from_hresult(E_POINTER))
                .and_then(|w| w.draw_icon(icon, rect)),
        )
    }
}
