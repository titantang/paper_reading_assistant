//! Obsidian rendering and vault write boundary (Rust-owned).
//!
//! All Paper Note rendering, vault/folder validation, filename generation,
//! writing, and sync state live here behind typed commands. The webview only
//! calls `obsidian_*` commands and never assembles or sends note Markdown.

pub mod filename;
pub mod render;
pub mod settings;
pub mod sync;
pub mod validation;
