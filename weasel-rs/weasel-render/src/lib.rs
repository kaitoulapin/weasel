#![forbid(unsafe_code)]
//! Backend-neutral candidate UI orchestration. Platform integrations provide
//! measurements and present immutable scenes; native handles never enter here.
mod layout;
pub use layout::{LayoutMetrics, MeasureRole, build_layout};
mod panel;
pub use panel::{MoveDecision, MoveInput, PanelState, capture_region, small_caret_refinement};

#[cfg(feature = "vello")]
pub mod vello_backend;
