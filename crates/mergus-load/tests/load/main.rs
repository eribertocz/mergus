//! The integration tests of `mergus-load`, in one test binary so that each system links
//! one program for the crate (MG-REQ-0136.9).

mod encryption;
mod file_excel;
mod files;
mod held;
mod incremental;
mod inputs;
#[cfg(test)]
mod known;
mod pii;
mod pii_dev;
mod raw;
#[cfg(test)]
#[path = "../../../mergus-ports/tests/scratch/mod.rs"]
mod scratch;
mod simulation;
mod unclassified_pii;
mod work;
