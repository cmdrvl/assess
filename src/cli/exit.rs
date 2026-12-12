//! The exit-code contract lives in [`crate::exit`] so the portable library,
//! which has no CLI, maps decision bands to the same codes.
pub use crate::exit::AssessExit;
