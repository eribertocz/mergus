//! Read this repository, its files, crates and tests, for the checks of `xtask`
//!
//! Each module reads one thing: the workspace and its files, what `cargo metadata` and Git
//! say, and the text of Rust, JSON and YAML files. No module judges what it reads: the checks
//! are in `xtask`, the one member that may depend on this crate (MG-REQ-0126.8).

#![forbid(unsafe_code)]
#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "MG-REQ-0130: as `xtask`, whose code this is, the crate is repository automation, \
              not product code; it reads files and runs `cargo` and `git` directly \
              (spec-defect #37)"
)]

pub mod cargo;
pub mod failure;
pub mod json;
pub mod lexer;
pub mod metadata;
pub mod revision;
pub mod workspace;
pub mod yaml;

#[cfg(test)]
#[path = "../tests/support/mod.rs"]
mod support;
