//! WIC conversion of existing status icons. The caller still owns HICON;
//! GetIconInfo transfers two temporary HBITMAPs, tied to this RAII guard.
use super::{WindowGraphics, WindowResources, code};
use weasel_core::candidate::layout::Rect;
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

fn icon_source(imaging_factory: &IWICImagingFactory, icon: HICON) -> Result<IWICFormatConverter> {
    let mut info = OwnedIconInfo(ICONINFO::default());
    // SAFETY: HICON is borrowed from a live native icon slot, and
    // the two returned HBITMAPs are destroyed by the local guard.
    unsafe {
        GetIconInfo(icon, &mut info.0)?;
        let bitmap = info.bitmap();
        if bitmap.is_invalid() {
            return Err(Error::from_hresult(E_INVALIDARG));
        }
        let bitmap = imaging_factory.CreateBitmapFromHBITMAP(
            bitmap,
            HPALETTE::default(),
            WICBitmapUseAlpha,
        )?;
        let converted = imaging_factory.CreateFormatConverter()?;
        converted.Initialize(
            &bitmap,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None::<&IWICPalette>,
            0.0,
            WICBitmapPaletteTypeMedianCut,
        )?;
        Ok(converted)
    }
}
impl WindowResources {
    fn icon_bitmap(&self, icon: HICON) -> Result<ID2D1Bitmap1> {
        let converted = icon_source(&self.imaging_factory, icon)?;
        // SAFETY: the WIC source is alive through creation.
        unsafe { self.context.CreateBitmapFromWicBitmap(&converted, None) }
    }
    #[cfg(feature = "vello-base")]
    pub(super) fn icon_pixels(&self, icon: isize) -> Result<(u32, u32, Vec<u8>)> {
        icon_pixels_from_factory(&self.imaging_factory, icon)
    }
}
#[cfg(feature = "vello-base")]
pub(super) fn icon_pixels_from_factory(
    imaging_factory: &IWICImagingFactory,
    icon: isize,
) -> Result<(u32, u32, Vec<u8>)> {
    let source = icon_source(imaging_factory, HICON(icon as *mut _))?;
    let (mut width, mut height) = (0, 0);
    // SAFETY: the converter is valid and the destination buffer is sized to the image.
    unsafe {
        source.GetSize(&mut width, &mut height)?;
        let mut pixels = vec![0; (width as usize) * (height as usize) * 4];
        source.CopyPixels(std::ptr::null(), width * 4, &mut pixels)?;
        Ok((width, height, pixels))
    }
}
impl WindowResources {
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

// Status icon file/library selection lives beside the WIC cache. Resource IDs
// are generated from the same manifest as the native executable resources.
use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
use weasel_core::{Style, candidate::scene::IconRole, icon_ids};
use windows_sys::Win32::{
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::{
        DestroyIcon, GetSystemMetrics, IMAGE_ICON, LR_LOADFROMFILE, LR_SHARED, LoadImageW,
        SM_CXICON,
    },
};
struct IconLease {
    handle: isize,
    owned: bool,
}
impl Drop for IconLease {
    fn drop(&mut self) {
        if self.owned && self.handle != 0 {
            // SAFETY: LR_LOADFROMFILE created a private HICON. Shared
            // resource icons never reach DestroyIcon.
            unsafe {
                DestroyIcon(self.handle as _);
            }
        }
    }
}
#[derive(Default)]
struct IconSlot {
    path: Vec<u16>,
    icon: Option<IconLease>,
}
impl IconSlot {
    fn resolve(&mut self, file: &[u16], fallback: u16) -> (isize, bool) {
        let changed = self.path != file || self.icon.is_none();
        if changed {
            self.path = file.to_vec();
            self.icon = None;
            let exists = !file.is_empty() && PathBuf::from(OsString::from_wide(file)).exists();
            let mut terminated = file.to_vec();
            terminated.push(0);
            // SAFETY: file name is terminated and live; MAKEINTRESOURCE
            // is a numeric resource identifier in the process image, as
            // in the legacy renderer. LoadImage validates the handle.
            let handle = unsafe {
                let instance = GetModuleHandleW(std::ptr::null());
                let size = GetSystemMetrics(SM_CXICON);
                if exists {
                    LoadImageW(
                        instance,
                        terminated.as_ptr(),
                        IMAGE_ICON,
                        size,
                        size,
                        LR_LOADFROMFILE,
                    )
                } else {
                    LoadImageW(
                        instance,
                        fallback as usize as *const u16,
                        IMAGE_ICON,
                        size,
                        size,
                        LR_SHARED,
                    )
                }
            } as isize;
            if handle != 0 {
                self.icon = Some(IconLease {
                    handle,
                    owned: exists,
                });
            }
        }
        (self.icon.as_ref().map_or(0, |i| i.handle), changed)
    }
}
#[derive(Default)]
pub(super) struct StatusIcons {
    ascii: IconSlot,
    chinese: IconSlot,
    full: IconSlot,
    half: IconSlot,
    disabled: IconSlot,
}
impl StatusIcons {
    pub(super) fn resolve(&mut self, role: IconRole, style: &Style) -> (isize, bool) {
        match role {
            IconRole::Ascii => self.ascii.resolve(&style.current_ascii_icon, icon_ids::EN),
            IconRole::Chinese => self
                .chinese
                .resolve(&style.current_zhung_icon, icon_ids::ZH),
            IconRole::Full => self
                .full
                .resolve(&style.current_full_icon, icon_ids::FULL_SHAPE),
            IconRole::Half => self
                .half
                .resolve(&style.current_half_icon, icon_ids::HALF_SHAPE),
            IconRole::Disabled => self.disabled.resolve(&[], icon_ids::RELOAD),
            _ => (0, false),
        }
    }
}
