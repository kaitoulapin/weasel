//! Native ABI boundary. All C-facing ownership and pointer checks live here.
mod config;
mod registry;
mod runtime;
mod session;
mod snapshot;

type NativeEngine = crate::SessionEngine<'static>;
