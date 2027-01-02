//! The integration tests of `mergus-quality`, in one test binary so that each system links
//! one program for the crate (MG-REQ-0136.9). Each module was a test binary of its own.

mod checks;
#[cfg(test)]
mod common;
mod failing;
mod lineage;
mod properties;
mod single_pass;
#[cfg(test)]
mod tried;
