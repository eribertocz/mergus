//! Back up, verify, roll back and migrate the state of a project.
//!
//! [`State`] holds the state roots of a project, checks and marks their version
//! (MG-REQ-1541), migrates them after a backup and restores the newest backup (MG-REQ-1553).
//! [`deprecated`] finds each deprecated form of the files of a project and [`rewrite`] writes
//! the new one (MG-REQ-1554). [`audit_chain`] and [`environment_chain`] walk the hash chains
//! (MG-REQ-1054). [`verify`] checks a copy made while Mergus was stopped (MG-REQ-1551).
//! [`roll_back`] moves the pointer of an environment back to the first earlier manifest never
//! withdrawn, which [`find_rollback`] finds (MG-REQ-1226).

#![forbid(unsafe_code)]

mod chains;
mod copy;
mod error;
mod finding;
mod forms;
mod migration;
mod rollback;
mod saved;
mod state;
mod tables;
mod verify;

use mergus_ports::{Database, FileSystem};

pub use chains::{audit_chain, environment_chain};
pub use copy::{PROJECT, missing_project, plain};
pub use error::UpkeepError;
pub use forms::{Rewriting, deprecated, references, rewrite};
pub use migration::Migrated;
pub use rollback::{RollbackError, RollbackPlan, find_rollback, roll_back};
pub use state::State;
pub use verify::{CopyToVerify, verify};

/// The ports the upkeep uses.
#[derive(Clone, Copy)]
pub struct UpkeepPorts<'a> {
    /// The files of the project.
    pub files: &'a dyn FileSystem,
    /// The DuckDB that reads the tables of a copy; `None` without a cache for its extensions.
    pub database: Option<&'a dyn Database>,
    /// The DuckDB that opens the ops database; `None` leaves that database alone.
    pub ops_database: Option<&'a dyn Database>,
}
