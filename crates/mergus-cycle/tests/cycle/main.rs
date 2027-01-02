//! The integration tests of `mergus-cycle`, in one test binary so that each system links
//! one program for the crate (MG-REQ-0136.9).

mod code_hashes;
#[cfg(test)]
mod fingerprint;
mod intermediate;
mod port_failures;
mod preview;
mod prod;
#[cfg(test)]
mod project;
#[cfg(test)]
mod reuse;
mod run_cycle;
#[cfg(test)]
#[path = "../../../mergus-ports/tests/scratch/mod.rs"]
mod scratch;
#[cfg(test)]
#[path = "../../../mergus-ports/tests/server/mod.rs"]
mod server;
mod spill;
mod two_environments;
