//! Native ABI boundary. All C-facing ownership and pointer checks live here.
mod config;
mod policy;
mod registry;
mod response;
mod runtime;
mod session;
mod snapshot;

type NativeEngine = crate::SessionEngine<'static>;
