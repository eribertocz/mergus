//! The integration tests of `mergus-publish`, in one test binary so that each system links
//! one program for the crate (MG-REQ-0136.9).

mod current;
mod freshness;
mod lease;
mod lease_races;
mod menura_contract;
mod pii_labels;
mod schema_gate;
#[cfg(test)]
#[path = "../../../mergus-ports/tests/scratch/mod.rs"]
mod scratch;
mod stage6;
