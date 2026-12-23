//! The command API: one typed function for every command.

#![forbid(unsafe_code)]


pub mod command;
#[doc(hidden)]
#[allow(
    missing_docs,
    clippy::missing_errors_doc,
    clippy::missing_panics_doc,
    clippy::must_use_candidate,
    reason = "MG-REQ-0116: `mergus-cli` still reaches what is not behind the command API yet; \
              the last command that moves makes this module private (#810)"
)]
pub mod commands;

mod upkeep;
