#![deny(unsafe_op_in_unsafe_fn)]
//! Rime session policy for Weasel, independent of Windows UI and IPC.

mod ffi;
mod key;
mod policy;
mod registry;
mod response;
mod session;
mod snapshot;

pub use key::KeyEvent;
pub use session::SessionEngine;
pub use snapshot::{
    Candidate, CandidateLabel, Commit, Composition, Context, Menu, NativeText, Status,
};

// The server links a single Rust static archive, including the existing
// common style/localization exports, rather than two copies of Rust std.
use weasel_core as _;
