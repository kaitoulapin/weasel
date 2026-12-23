//! Scoped ownership of snapshots allocated by the existing librime runtime.
use librime_sys::{RimeApi, RimeCommit, RimeContext, RimeSessionId, RimeStatus};
use std::ffi::{CStr, c_char, c_int};
use std::{marker::PhantomData, ptr::NonNull};

use crate::SessionEngine;

/// A borrowed native string. The pointer may be used directly by a synchronous
/// C consumer; Rust callers can request a CStr without copying. Avoid repeated
/// strlen scans merely to forward a pointer across the ABI.
#[derive(Clone, Copy)]
pub struct NativeText<'a> {
    ptr: NonNull<c_char>,
    _borrow: PhantomData<&'a CStr>,
}

impl<'a> NativeText<'a> {
    pub fn as_c_str(self) -> &'a CStr {
        // SAFETY: this text is borrowed from an owned native snapshot; its
        // NUL-terminated storage remains live for the entire lifetime.
        unsafe { CStr::from_ptr(self.ptr.as_ptr()) }
    }

    pub fn as_ptr(self) -> *const c_char {
        self.ptr.as_ptr()
    }
}

struct NativeSnapshot<'a, T> {
    raw: T,
    free: unsafe extern "C" fn(*mut T) -> c_int,
    _runtime: PhantomData<&'a RimeApi>,
}

impl<'a, T: Default> NativeSnapshot<'a, T> {
    // The sys crate's Default initializes the versioned struct's data_size.
    fn read(
        _runtime: &'a RimeApi,
        id: RimeSessionId,
        get: unsafe extern "C" fn(RimeSessionId, *mut T) -> c_int,
        free: unsafe extern "C" fn(*mut T) -> c_int,
    ) -> Option<Self> {
        let mut raw = T::default();
        // SAFETY: the runtime owner serializes accesses, and this is a
        // correctly initialized output buffer for the matching native getter.
        if unsafe { get(id, &mut raw) } == 0 {
            return None;
        }
        Some(Self {
            raw,
            free,
            _runtime: PhantomData,
        })
    }

    // Tie strings returned by a native getter to the snapshot's lifetime.
    fn text(&self, value: *const c_char) -> Option<NativeText<'_>> {
        NonNull::new(value.cast_mut()).map(|ptr| NativeText {
            ptr,
            _borrow: PhantomData,
        })
    }
}

impl<T> Drop for NativeSnapshot<'_, T> {
    fn drop(&mut self) {
        // SAFETY: the matching getter succeeded exactly once. Its matching
        // free function releases the output while the native runtime is live.
        unsafe { (self.free)(&mut self.raw) };
    }
}

pub struct Commit<'a>(NativeSnapshot<'a, RimeCommit>);
impl Commit<'_> {
    pub fn text(&self) -> Option<NativeText<'_>> {
        self.0.text(self.0.raw.text)
    }
}

pub struct Status<'a>(NativeSnapshot<'a, RimeStatus>);
impl Status<'_> {
    pub fn schema_id(&self) -> Option<NativeText<'_>> {
        self.0.text(self.0.raw.schema_id)
    }
    pub fn schema_name(&self) -> Option<NativeText<'_>> {
        self.0.text(self.0.raw.schema_name)
    }
    pub fn ascii_mode(&self) -> bool {
        self.0.raw.is_ascii_mode != 0
    }
    pub fn composing(&self) -> bool {
        self.0.raw.is_composing != 0
    }
    pub fn disabled(&self) -> bool {
        self.0.raw.is_disabled != 0
    }
    pub fn full_shape(&self) -> bool {
        self.0.raw.is_full_shape != 0
    }
    pub fn simplified(&self) -> bool {
        self.0.raw.is_simplified != 0
    }
    pub fn traditional(&self) -> bool {
        self.0.raw.is_traditional != 0
    }
    pub fn ascii_punct(&self) -> bool {
        self.0.raw.is_ascii_punct != 0
    }
}

/// Byte offsets are the original native values. The Windows frontend still
/// has to map them to UTF-16 code units for its existing wire format.
pub struct Composition<'a> {
    pub preedit: Option<NativeText<'a>>,
    pub length: i32,
    pub cursor_pos: i32,
    pub sel_start: i32,
    pub sel_end: i32,
}
pub struct Menu {
    pub num_candidates: usize,
    pub page_no: i32,
    pub highlighted: i32,
    pub is_last_page: bool,
}
pub enum CandidateLabel<'a> {
    Text(NativeText<'a>),
    /// Legacy selection keys are single C char values promoted to wchar_t.
    Unit(u16),
}
pub struct Candidate<'a> {
    pub text: Option<NativeText<'a>>,
    pub comment: Option<NativeText<'a>>,
    pub label: CandidateLabel<'a>,
}

pub struct Context<'a>(NativeSnapshot<'a, RimeContext>);
impl Context<'_> {
    pub fn composition(&self) -> Composition<'_> {
        let c = &self.0.raw.composition;
        Composition {
            preedit: self.0.text(c.preedit),
            length: c.length,
            cursor_pos: c.cursor_pos,
            sel_start: c.sel_start,
            sel_end: c.sel_end,
        }
    }
    pub fn commit_preview(&self) -> Option<NativeText<'_>> {
        self.0.text(self.0.raw.commit_text_preview)
    }
    pub fn menu(&self) -> Menu {
        let menu = &self.0.raw.menu;
        let count = if menu.candidates.is_null()
            || menu.num_candidates < 0
            || menu.num_candidates > menu.page_size
        {
            0
        } else {
            menu.num_candidates as usize
        };
        Menu {
            num_candidates: count,
            page_no: menu.page_no,
            highlighted: menu.highlighted_candidate_index,
            is_last_page: menu.is_last_page != 0,
        }
    }
    pub fn candidate(&self, index: usize) -> Option<Candidate<'_>> {
        if index >= self.menu().num_candidates {
            return None;
        }
        let raw = &self.0.raw;
        // SAFETY: the successful context owns num_candidates array entries.
        let candidate = unsafe { &*raw.menu.candidates.add(index) };
        // Native labels are allocated for page_size entries by librime.
        let has_labels = raw.data_size.saturating_add(size_of::<c_int>() as i32)
            > std::mem::offset_of!(RimeContext, select_labels) as i32;
        let label = if has_labels && !raw.select_labels.is_null() {
            // SAFETY: index was bounded by both num_candidates and page_size.
            let ptr = unsafe { *raw.select_labels.add(index) };
            self.0.text(ptr).map(CandidateLabel::Text)
        } else {
            None
        };
        let label = label.unwrap_or_else(|| {
            let key = self
                .0
                .text(raw.menu.select_keys)
                .and_then(|keys| keys.as_c_str().to_bytes().get(index).copied());
            CandidateLabel::Unit(key.map_or_else(
                || u16::from(b'0') + ((index + 1) % 10) as u16,
                |byte| (byte as c_char) as u16,
            ))
        });
        Some(Candidate {
            text: self.0.text(candidate.text),
            comment: self.0.text(candidate.comment),
            label,
        })
    }
}

impl SessionEngine<'_> {
    pub fn take_commit(&self, id: RimeSessionId) -> Option<Commit<'_>> {
        if !self.running() {
            return None;
        }
        let api = self.api();
        NativeSnapshot::read(api, id, api.get_commit.unwrap(), api.free_commit.unwrap()).map(Commit)
    }
    pub fn status(&self, id: RimeSessionId) -> Option<Status<'_>> {
        if !self.running() {
            return None;
        }
        let api = self.api();
        NativeSnapshot::read(api, id, api.get_status.unwrap(), api.free_status.unwrap()).map(Status)
    }
    pub fn context(&self, id: RimeSessionId) -> Option<Context<'_>> {
        if !self.running() {
            return None;
        }
        let api = self.api();
        NativeSnapshot::read(api, id, api.get_context.unwrap(), api.free_context.unwrap())
            .map(Context)
    }
}
