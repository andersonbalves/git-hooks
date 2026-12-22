//! Effects: the only part of the crate that touches files, the network, child
//! processes or the clock.
//!
//! Each module is small and sits behind plain functions or a trait, so the
//! use cases in `app` can run against fakes in tests.

pub mod archive;
pub mod clipboard;
pub mod fs;
pub mod git;
pub mod github;
pub mod http;
pub mod paths;
pub mod process;
pub mod user_config;
pub mod yaml;
