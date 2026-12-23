#![deny(unsafe_op_in_unsafe_fn)]
//! Rime session policy for Weasel, independent of Windows UI and IPC.

mod dispatch;
mod ffi;
mod key;
mod policy;
mod presentation;
mod registry;
mod response;
mod service;
mod session;

pub use key::KeyEvent;
pub use session::SessionEngine;

// The server links a single Rust static archive, including the existing
// common style/localization exports, rather than two copies of Rust std.
use weasel_core as _;

// Link the native transport exports into the same Rust static archive.
#[cfg(windows)]
use weasel_ipc as _;
