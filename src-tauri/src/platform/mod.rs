//! Platform adapters.
//!
//! OS-specific behavior (application paths, atomic filesystem writes, secret
//! storage, Obsidian file coordination, URL opening) is isolated here behind
//! small Rust interfaces so SQLite and command code stay free of hardcoded
//! system paths.

pub mod fs;
pub mod obsidian;
pub mod paths;
pub mod secrets;
