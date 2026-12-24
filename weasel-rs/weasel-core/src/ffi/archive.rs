//! Native archive adapter. All borrowed storage is scoped to a single call.
use crate::archive::{self, Attribute, Candidates, Text};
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
/// The CXX snapshot must remain readable for the entire synchronous call.
/// The callback must not retain the borrowed output or unwind across the ABI.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_archive_encode_style(
    style: *const crate::Style,
    user: *mut c_void,
    output: Option<Output>,
) -> i32 {
    // SAFETY: the test host borrows its live CXX snapshot for this call.
    let (Some(style), Some(output)) = (unsafe { style.as_ref() }, output) else {
        return 0;
    };
    let payload = style.encode_archive();
    // SAFETY: the payload and callback context remain live until return.
    unsafe { output(user, payload.as_ptr(), payload.len()) }
}
