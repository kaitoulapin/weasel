//! Native ABI boundary. All C-facing ownership and pointer checks live here.
mod bridge;
pub(crate) mod config;
mod operations;
mod presentation;
mod response;
pub(crate) mod runtime;
mod service;
mod snapshot;

type NativeEngine = crate::SessionEngine;
