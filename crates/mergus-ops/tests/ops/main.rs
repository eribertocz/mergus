//! The integration tests of `mergus-ops`, in one test binary so that each system links
//! one program for the crate (MG-REQ-0136.9). Each module was a test binary of its own.

mod alerts;
mod audit;
mod audit_at;
mod audit_growth;
#[cfg(test)]
mod common;
mod follow;
mod freshness;
mod journal;
mod journal_durable;
mod journal_lock;
mod lineage;
mod lineage_trust;
mod log;
mod report;
mod retention;
mod rows;
mod run_state;
#[cfg(test)]
#[path = "../../../mergus-ports/tests/scratch/mod.rs"]
mod scratch;
#[cfg(test)]
mod served;
#[cfg(test)]
#[path = "../../../mergus-ports/tests/server/mod.rs"]
mod server;
mod state_version;
mod status;
mod store;
mod why;
