//! The integration tests of `mergus-plan`, in one test binary so that each system links
//! one program for the crate (MG-REQ-0136.9). Each module was a test binary of its own.

mod backfill;
mod code;
mod column_lineage;
#[cfg(test)]
mod common;
mod execution_gates;
mod fingerprint;
mod gates;
mod lineage;
mod lookback;
mod names;
mod parameters;
mod plan;
mod refresh;
mod segments;
mod snapshots;
mod stored;
