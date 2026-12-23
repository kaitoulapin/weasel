//! Compact C ABI for request dispatch and client metadata parsing.
use std::ffi::c_int;
#[cfg(feature = "native-test-api")]
use std::ffi::{CStr, c_char};
#[cfg(feature = "native-test-api")]
use std::slice;

use super::NativeEngine;
use crate::dispatch::{self, Command};
#[cfg(feature = "native-test-api")]
use crate::key::KeyEvent;
use crate::registry::{IpcId, SessionRegistry};

#[cfg(feature = "native-test-api")]
#[repr(C)]
pub struct Request {
    command: c_int,
    id: IpcId,
    index: usize,
    keycode: u16,
    mask: u16,
    value: c_int,
    name: *const c_char,
}

#[cfg(feature = "native-test-api")]
#[repr(C)]
pub struct ResultView {
    target: IpcId,
    effects: u32,
    handled: c_int,
}

/// # Safety
/// Engine and registry are separate live handles; registry is exclusive.
/// Request, optional NUL-terminated name, and output remain valid.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_dispatch(
    engine: *const NativeEngine,
    registry: *mut SessionRegistry,
    request: *const Request,
    output: *mut ResultView,
) -> c_int {
    if output.is_null() {
        return 0;
    }
    // SAFETY: caller serializes access and supplies valid request storage.
    let (Some(engine), Some(registry), Some(request)) = (
        unsafe { engine.as_ref() },
        unsafe { registry.as_mut() },
        unsafe { request.as_ref() },
    ) else {
        return 0;
    };
    let command = match request.command {
        0 => Command::Find,
        1 => Command::Remove,
        2 => Command::Key(KeyEvent {
            code: request.keycode,
            modifiers: request.mask,
        }),
        3 => Command::Commit,
        4 => Command::Clear,
        5 => Command::Select(request.index),
        6 => Command::Highlight(request.index),
        7 => Command::Page(request.value != 0),
        8 => Command::FocusIn,
        9 => Command::FocusOut,
        10 => Command::Position,
        // SAFETY: caller supplies a live NUL-terminated name.
        11 if !request.name.is_null() => {
            Command::SetOption(unsafe { CStr::from_ptr(request.name) }, request.value != 0)
        }
        _ => return 0,
    };
    let result = dispatch::dispatch(engine, registry, request.id, command);
    // SAFETY: caller supplies writable result storage.
    unsafe {
        output.write(ResultView {
            target: result.target,
            effects: result.effects,
            handled: result.handled.into(),
        })
    };
    1
}

/// # Safety
/// Input must point to len UTF-16 units. Offset and length are distinct
/// writable size_t outputs. No pointers are retained.
#[cfg(feature = "native-test-api")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_client_app_span(
    input: *const u16,
    len: usize,
    offset: *mut usize,
    length: *mut usize,
) -> c_int {
    if input.is_null() || offset.is_null() || length.is_null() || len > isize::MAX as usize / 2 {
        return 0;
    }
    // SAFETY: caller supplies a bounded input span.
    let input = unsafe { slice::from_raw_parts(input, len) };
    let Some(range) = dispatch::client_app(input) else {
        return 0;
    };
    // SAFETY: range is fully within input and outputs are writable.
    unsafe {
        offset.write(range.start);
        length.write(range.len());
    }
    1
}

/// # Safety
/// Engine must remain live throughout this synchronous read.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_tray_refresh_delayed(
    engine: *const NativeEngine,
    session: rime_api::SessionId,
) -> c_int {
    // SAFETY: caller retains engine.
    unsafe { engine.as_ref() }
        .is_none_or(|engine| dispatch::tray_delayed(engine, session))
        .into()
}

/// # Safety
/// Both state handles are live and exclusively accessed under the dispatch
/// gate. Target points to writable storage; no borrow survives this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn weasel_engine_set_ascii_mode(
    engine: *const NativeEngine,
    registry: *mut SessionRegistry,
    id: IpcId,
    enabled: c_int,
    target: *mut IpcId,
) -> c_int {
    let (Some(engine), Some(registry), Some(target)) = (
        unsafe { engine.as_ref() },
        unsafe { registry.as_mut() },
        unsafe { target.as_mut() },
    ) else {
        return 0;
    };
    let plan = dispatch::dispatch(
        engine,
        registry,
        id,
        Command::SetOption(c"ascii_mode", enabled != 0),
    );
    *target = plan.target();
    1
}
