//! Native archive adapter. All borrowed storage is scoped to a single call.
use crate::archive::{self, Attribute, Candidates, StyleField, Text};
use std::{ffi::c_void, slice};

#[repr(C)]
#[derive(Clone, Copy)]
struct Wide {
    data: *const u16,
    len: usize,
}

#[repr(C)]
struct TextView {
    text: Wide,
    attributes: *const Attribute,
    attribute_count: usize,
}

#[repr(C)]
struct Group {
    data: *const TextView,
    len: usize,
}

#[repr(C)]
pub struct CandidatesView {
    current_page: i32,
    total_pages: i32,
    highlighted: i32,
    is_last_page: i32,
    candies: Group,
    comments: Group,
    labels: Group,
}

#[repr(C)]
pub struct StyleFieldView {
    // The only permitted field kinds are integer and UTF-16 text.
    kind: i32,
    number: i32,
    text: Wide,
}

type Output = unsafe extern "C" fn(*mut c_void, *const u16, usize) -> i32;

/// # Safety
/// Nonempty slices must have valid, aligned storage for the call's lifetime.
unsafe fn borrow<'a, T>(data: *const T, len: usize) -> Option<&'a [T]> {
    if len == 0 {
        return Some(&[]);
    }
    if data.is_null() || len > isize::MAX as usize / size_of::<T>() {
        return None;
    }
    // SAFETY: caller retains all referenced input storage.
    Some(unsafe { slice::from_raw_parts(data, len) })
}

/// # Safety
/// The group and every nested text and attribute slice remain readable.
unsafe fn group(view: &Group) -> Option<Vec<Text<'_>>> {
    // SAFETY: native wrapper retains the group and all of its children.
    unsafe { borrow(view.data, view.len)? }
        .iter()
        .map(|item| {
            // SAFETY: each child slice belongs to the same borrowed native group.
            let (units, attributes) = unsafe {
                (
                    borrow(item.text.data, item.text.len)?,
                    borrow(item.attributes, item.attribute_count)?,
                )
            };
            Some(Text { units, attributes })
        })
        .collect()
}

/// # Safety
/// All nested input pointers and output callback must be valid for this call.
/// Callback must not retain the buffer or unwind across the ABI.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_archive_encode_candidates(
    view: *const CandidatesView,
    user: *mut c_void,
    output: Option<Output>,
) -> i32 {
    // SAFETY: caller retains a valid view.
    let (Some(view), Some(output)) = (unsafe { view.as_ref() }, output) else {
        return 0;
    };
    // SAFETY: both groups and their child buffers are borrowed.
    let (Some(candies), Some(comments), Some(labels)) = (
        unsafe { group(&view.candies) },
        unsafe { group(&view.comments) },
        unsafe { group(&view.labels) },
    ) else {
        return 0;
    };
    let payload = archive::encode_candidates(&Candidates {
        current_page: view.current_page,
        total_pages: view.total_pages,
        highlighted: view.highlighted,
        is_last_page: view.is_last_page != 0,
        candies: &candies,
        comments: &comments,
        labels: &labels,
    });
    // SAFETY: payload remains valid until the synchronous callback returns.
    unsafe { output(user, payload.as_ptr(), payload.len()) }
}

/// # Safety
/// Fields and nonempty text slices must remain valid for the call. Callback
/// must not retain the buffer or unwind across the ABI.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_archive_encode_style(
    fields: *const StyleFieldView,
    count: usize,
    user: *mut c_void,
    output: Option<Output>,
) -> i32 {
    // SAFETY: caller retains the field array and its children.
    let (Some(fields), Some(output)) = (unsafe { borrow(fields, count) }, output) else {
        return 0;
    };
    let Some(fields) = fields
        .iter()
        .map(|field| match field.kind {
            0 => Some(StyleField::Number(field.number)),
            // SAFETY: the caller retains the text for every text-kind field.
            1 => Some(StyleField::Text(unsafe {
                borrow(field.text.data, field.text.len)?
            })),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()
    else {
        return 0;
    };
    let payload = archive::encode_style(&fields);
    // SAFETY: payload remains borrowed only during the call.
    unsafe { output(user, payload.as_ptr(), payload.len()) }
}
