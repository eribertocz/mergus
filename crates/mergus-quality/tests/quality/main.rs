//! The integration tests of `mergus-quality`, in one test binary so that each system links
//! one program for the crate (MG-REQ-0136.9). Each module was a test binary of its own.

mod clock;
#[cfg(test)]
mod common;
mod failing;
mod incremental;
mod lineage;
mod patterns;
mod properties;
mod row;
mod single_pass;
mod syntax;
mod tables;
