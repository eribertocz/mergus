//! The integration tests of `mergus-contracts`, in one test binary so that each system links
//! one program for the crate (MG-REQ-0136.9). Each module was a test binary of its own.

// The generated fixtures name `crate::Contract` and `crate::ContractSchema`, as the library's
// own generated code does; the test binary's root provides them.
use mergus_contracts::{Contract, ContractSchema};

mod canonical;
#[cfg(test)]
mod common;
mod emit;
mod events;
#[path = "../fixtures/generated/mod.rs"]
mod generated;
mod interval;
mod manifest_versions;
mod plan;
mod properties;
mod read;
mod run_status;
mod schemas;
mod time;
mod validate;
