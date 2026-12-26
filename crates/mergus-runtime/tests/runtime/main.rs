//! The integration tests of `mergus-runtime`, in one test binary so that each system links
//! one program for the crate (MG-REQ-0136.9).

mod command;
#[cfg(test)]
mod session;
#[cfg(test)]
mod ui;
