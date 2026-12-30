//! DirectWrite fragment ownership and glyph font cache.
use super::*;

#[derive(Clone)]
pub(in crate::graphics) struct CapturedFont {
    pub(super) data: FontData,
    pub(super) normalized_coords: Vec<i16>,
}

pub(in crate::graphics) type Fonts = Arc<Mutex<VecDeque<(IDWriteFontFace, CapturedFont)>>>;
#[cfg(all(test, feature = "independent-renderer", feature = "vello-gpu"))]
pub(in crate::graphics) fn font_cache_report(fonts: &Fonts) -> (usize, usize, usize) {
    let cache = fonts.lock().unwrap();
    let mut ids = std::collections::HashSet::new();
    let bytes = cache
        .iter()
        .map(|(_, font)| &font.data.data)
        .filter(|blob| ids.insert(blob.id()))
        .map(|blob| blob.as_ref().len())
        .sum();
    (cache.len(), ids.len(), bytes)
}
/// Owns the DirectWrite fragment lock and the stream. No pointer escapes the
/// lock's lifetime, including when a glyph run outlives its layout/cache.
pub(super) struct FontFragment {
    stream: IDWriteFontFileStream,
    context: *mut c_void,
    bytes: std::ptr::NonNull<u8>,
    len: usize,
}
impl FontFragment {
    pub(super) fn read(stream: IDWriteFontFileStream) -> Result<Self> {
        // SAFETY: the stream is owned and its successful fragment acquisition
        // is paired with exactly one release, including the null-pointer case.
        unsafe {
            let size = stream.GetFileSize()?;
            if size == 0 || size > 128 * 1024 * 1024 {
                return Err(E_FAIL.into());
            }
            let (mut bytes, mut context) = (std::ptr::null_mut(), std::ptr::null_mut());
            stream.ReadFileFragment(&mut bytes, 0, size, &mut context)?;
            let Some(bytes) = std::ptr::NonNull::new(bytes.cast::<u8>()) else {
                stream.ReleaseFileFragment(context);
                return Err(E_POINTER.into());
            };
            Ok(Self {
                stream,
                context,
                bytes,
                len: size as usize,
            })
        }
    }
    fn bytes(&self) -> &[u8] {
        // SAFETY: DirectWrite supplies a read-only fragment of this length,
        // retained by the owned lease until Drop. Length is bounded above.
        unsafe { std::slice::from_raw_parts(self.bytes.as_ptr(), self.len) }
    }
}
impl Drop for FontFragment {
    fn drop(&mut self) {
        // SAFETY: the context was obtained from this stream; release once.
        unsafe { self.stream.ReleaseFileFragment(self.context) }
    }
}

/// Only used for the system local-file loader, not arbitrary custom streams.
/// The SDK's read-only locked fragment can be shared like immutable font bytes.
pub(super) struct LocalFontFragment(pub(super) FontFragment);
// SAFETY: IDWriteFontFileStream is Send + Sync in windows-rs, and DirectWrite
// documents that stream methods can be called concurrently from any thread.
// The context is opaque and is only returned to that stream, never dereferenced.
unsafe impl Send for LocalFontFragment {}
// SAFETY: the system-loader fragment is immutable while locked, and the last
// Arc owner alone releases it, after all borrowed byte slices have ended.
unsafe impl Sync for LocalFontFragment {}
impl AsRef<[u8]> for LocalFontFragment {
    fn as_ref(&self) -> &[u8] {
        self.0.bytes()
    }
}

fn face_coordinates(face: &IDWriteFontFace, data: &FontData) -> Result<Vec<i16>> {
    let Ok(variable) = face.cast::<IDWriteFontFace5>() else {
        return Ok(Vec::new());
    };
    // SAFETY: the font face is owned on this thread; the generated projection
    // passes the slice and its exact length to DirectWrite.
    let axes = unsafe {
        if !variable.HasVariations().as_bool() {
            return Ok(Vec::new());
        }
        let mut values =
            vec![DWRITE_FONT_AXIS_VALUE::default(); variable.GetFontAxisValueCount() as usize];
        variable.GetFontAxisValues(&mut values)?;
        values
    };
    let axes = axes
        .iter()
        .map(|axis| (axis.axisTag.0.to_le_bytes(), axis.value))
        .collect::<Vec<_>>();
    normalize_font_axes(data, &axes).map_err(|error| Error::new(E_FAIL, error))
}

pub(super) fn font_data(face: &IDWriteFontFace, fonts: &Fonts) -> Result<CapturedFont> {
    if let Some((_, data)) = fonts
        .lock()
        .map_err(|_| Error::from_hresult(E_FAIL))?
        .iter()
        .find(|(key, _)| key == face)
    {
        return Ok(data.clone());
    }
    // SAFETY: all COM leases are owned, the file reference key outlives stream
    // creation, and the fragment guard releases the SDK's borrowed memory.
    let data = unsafe {
        let mut count = 0;
        face.GetFiles(&mut count, None)?;
        if count != 1 {
            return Err(E_NOTIMPL.into());
        }
        let mut file = None;
        face.GetFiles(&mut count, Some(&mut file))?;
        let file = file.ok_or_else(|| Error::from_hresult(E_POINTER))?;
        let (mut key, mut key_size) = (std::ptr::null_mut(), 0);
        file.GetReferenceKey(&mut key, &mut key_size)?;
        let loader = file.GetLoader()?;
        let fragment = FontFragment::read(loader.CreateStreamFromKey(key, key_size)?)?;
        let blob = if cfg!(feature = "vello-gpu")
            && std::env::var_os("WEASEL_VELLO_FONT_COPY").is_none()
            && loader.cast::<IDWriteLocalFontFileLoader>().is_ok()
        {
            Blob::new(Arc::new(LocalFontFragment(fragment)))
        } else {
            Blob::from(fragment.bytes().to_vec())
        };
        FontData::new(blob, face.GetIndex())
    };
    let normalized_coords = face_coordinates(face, &data)?;
    let data = CapturedFont {
        data,
        normalized_coords,
    };
    let mut cache = fonts.lock().map_err(|_| Error::from_hresult(E_FAIL))?;
    if cache.len() >= 24 {
        cache.pop_front();
    }
    cache.push_back((face.clone(), data.clone()));
    Ok(data)
}
