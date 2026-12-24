//! The integration tests of `mergus-catalog`, in one test binary so that each system links
//! one program for the crate (MG-REQ-0136.9). Each module was a test binary of its own.

mod aggregate;
mod chain;
#[cfg(test)]
mod common;
mod guarantees;
mod history;
mod location;
mod manifest;
mod members;
mod menura_contract;
mod pending;
mod pins;
mod properties;
mod publish;
mod schema_document;
#[cfg(test)]
#[path = "../../../mergus-ports/tests/scratch/mod.rs"]
mod scratch;
mod snapshots;
mod state_document;
mod state_rules;
mod state_version;
mod store;
mod withdrawn;
mod writers;
