//! The integration tests of `mergus-contracts`, in one test binary so that each system links
//! one program for the crate (MG-REQ-0136.9). Each module was a test binary of its own.

mod canonical;
mod common;
mod emit;
mod events;
mod plan;
mod read;
mod run_status;
mod schemas;
mod validate;
