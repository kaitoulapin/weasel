#![deny(unsafe_op_in_unsafe_fn)]

mod ffi;
mod style;

pub use style::{ColorFormat, parse_color};
