//! Native ABI boundary. All C-facing ownership and pointer checks live here.
pub(crate) mod config;
mod dispatch;
mod policy;
mod presentation;
mod registry;
mod response;
pub(crate) mod runtime;
mod service;
mod session;
mod snapshot;

type NativeEngine = crate::SessionEngine;
