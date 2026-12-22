//! Pure domain: types, validation and rules.
//!
//! Nothing in this module touches the disk, the network, the clock or the
//! terminal, and nothing is async. Functions take values and return values,
//! which is what makes the catalog rules cheap to test exhaustively.

pub mod catalog;
pub mod check;
pub mod config;
pub mod finding;
pub mod hook;
pub mod ids;
pub mod license;
pub mod lock;
pub mod manifest;
pub mod pins;
pub mod policy;
pub mod release;
pub mod version;
