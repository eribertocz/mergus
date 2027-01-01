//! The integration tests of `mergus-engine-polars`, in one test binary so that each system links
//! one program for the crate (MG-REQ-0136.9). Each module was a test binary of its own.

#[cfg(test)]
mod managed;
mod polars;
#[cfg(test)]
#[path = "../../../mergus-ports/tests/scratch/mod.rs"]
mod scratch;
