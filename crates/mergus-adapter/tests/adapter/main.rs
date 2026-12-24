//! The integration tests of `mergus-adapter`, in one test binary so that each system links
//! one program for the crate (MG-REQ-0136.9). Each module was a test binary of its own.

mod adapter;
mod deferred;
mod rows;
