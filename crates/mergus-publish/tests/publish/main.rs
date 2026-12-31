//! The integration tests of `mergus-publish`, in one test binary so that each system links
//! one program for the crate (MG-REQ-0136.9).

mod current;
mod freshness;
mod lake;
mod lease;
mod lease_races;
mod menura_contract;
mod pii_labels;
mod pii_lineage;
mod quality_rows;
mod schema_gate;
#[cfg(test)]
#[path = "../../../mergus-ports/tests/scratch/mod.rs"]
mod scratch;
#[cfg(test)]
#[path = "../../../mergus-cycle/tests/cycle/run_cycle/small_project.rs"]
mod small_project;
mod stage6;
mod stores;
