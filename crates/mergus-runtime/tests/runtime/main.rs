//! The integration tests of `mergus-runtime`, in one test binary so that each system links
//! one program for the crate (MG-REQ-0136.9). Each module was a test binary of its own.

mod change_classification;
mod diff;
mod encryption;
mod files;
mod held;
mod incremental;
mod inputs;
mod intermediate;
mod lease;
mod lease_races;
mod menura_contract;
mod pii;
mod pii_dev;
mod pii_labels;
mod pii_lineage;
mod port_failures;
mod preview;
mod profiles;
mod publish;
mod raw;
mod raw_symlink;
mod reuse;
mod run_cycle;
mod schedule;
mod schema_gate;
#[cfg(test)]
#[path = "../../../mergus-ports/tests/scratch/mod.rs"]
mod scratch;
mod simulation;
mod spill;
mod steps;
mod unclassified_pii;
