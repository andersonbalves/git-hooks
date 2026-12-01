//! `harness-tui` keeps the `git-hooks` catalog of mirrored upstream hook
//! repositories in sync with its sources.
//!
//! The crate is layered so that everything with a side effect sits at the edge:
//!
//! * [`domain`] holds types, validation and catalog rules. It is pure: no I/O,
//!   no clock, no network, no async.
//! * [`infra`] performs the effects (files, YAML text, HTTP, zip, `gh`, child
//!   processes) behind small traits, so callers can substitute fakes.
//! * [`app`] composes both into use cases that return values; nothing there
//!   prints or exits.
//! * [`headless`] and [`tui`] are the two front ends over the same use cases,
//!   and [`theme`] is the color vocabulary both share.

pub mod app;
pub mod domain;
pub mod headless;
pub mod infra;
pub mod theme;
pub mod tui;
