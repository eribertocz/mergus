//! The integration tests of `mergus-security`, in one test binary so that each system links
//! one program for the crate (MG-REQ-0136.9). Each module was a test binary of its own.

mod arguments;
mod audit;
mod labels;
mod pii;
mod python_environment;
mod secrets;
mod store;
mod witness;
