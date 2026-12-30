//! The integration tests of `mergus-sim`, in one test binary so that each system links
//! one program for the crate (MG-REQ-0136.9). Each module was a test binary of its own.

mod database;
mod differential;
mod durability;
mod every_fault;
mod failures;
mod faults;
mod file_system;
mod macros;
#[cfg(test)]
mod operations;
mod ports;
mod python;
mod query_each;
mod scenarios;
#[cfg(test)]
#[path = "../../../mergus-ports/tests/scratch/mod.rs"]
mod scratch;
mod simulation;
mod streams;
