//! The integration tests of `mergus-cycle`, in one test binary so that each system links
//! one program for the crate (MG-REQ-0136.9).

mod change_classification;
mod diff;
mod intermediate;
mod port_failures;
mod preview;
#[cfg(test)]
mod project;
mod run_cycle;
mod spill;
mod steps;
mod storage;
