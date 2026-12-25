//! Separate render protocol; not used by the synchronous input pipe.
pub mod persistent;
pub mod slots;
#[cfg(test)]
mod tests;
#[cfg(feature = "render-transport")]
pub mod transport;
pub mod wire;
