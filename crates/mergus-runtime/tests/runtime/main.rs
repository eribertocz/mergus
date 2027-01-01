//! The integration tests of `mergus-runtime`, in one test binary so that each system links
//! one program for the crate (MG-REQ-0136.9).

mod command;
#[cfg(test)]
mod declared;
#[cfg(test)]
mod declaring;
#[cfg(test)]
mod moving;
#[cfg(test)]
mod renaming;
#[cfg(test)]
#[path = "../../../mergus-ports/tests/scratch/mod.rs"]
mod scratch;
#[cfg(test)]
#[path = "../../../mergus-ports/tests/server/mod.rs"]
mod server;
#[cfg(test)]
mod session;
#[cfg(test)]
mod ui;
