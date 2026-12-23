//! The integration tests of `mergus-engine-duckdb`, in one test binary so that each system links
//! one program for the crate (MG-REQ-0136.9). Each module was a test binary of its own.

mod cancel;
mod checks;
mod engine;
mod hash;
mod history;
mod in_place;
mod locked;
mod numbered;
mod real;
mod rows;
#[cfg(test)]
#[path = "../../../mergus-ports/tests/scratch/mod.rs"]
mod scratch;
mod sessions;
mod shares;
mod values;
mod zones;
