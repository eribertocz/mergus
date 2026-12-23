//! The integration tests of `mergus-schedule`, in one test binary so that each system links
//! one program for the crate (MG-REQ-0136.9).

mod decisions;
mod driver;
mod safety;
#[path = "../../../mergus-load/tests/load/simulation.rs"]
mod simulation;
mod simultaneous;
mod state;
mod tick;
mod world;
