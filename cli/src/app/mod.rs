//! Use cases: catalog rules composed with effects.
//!
//! Functions here return values; they never print, exit or touch the
//! terminal. The front ends in `headless` and `tui` decide how to show them.

pub mod add_remove;
pub mod build;
pub mod check;
pub mod check_cache;
pub mod commit_flow;
pub mod diff;
pub mod doctor;
pub mod edit;
pub mod load;
pub mod profiles;
pub mod release_flow;
pub mod render;
pub mod sync;
pub mod text_diff;
pub mod update;
pub mod verify;

/// Offline test doubles for the network traits.
#[cfg(test)]
pub(crate) mod testing;
