//! Native CXX contracts; ownership and implementation remain in their domains.
#[cfg(feature = "graphics-base")]
#[allow(unsafe_code, reason = "generated CXX graphics boundary")]
pub(crate) mod graphics;
#[cfg(all(
    feature = "graphics",
    any(not(test), feature = "preview", feature = "independent-renderer")
))]
#[allow(unsafe_code, reason = "generated CXX panel boundary")]
pub(crate) mod panel;
#[cfg(all(feature = "native-layout-fixture", not(test)))]
#[allow(unsafe_code, reason = "generated CXX measurement adapter boundary")]
mod render;
