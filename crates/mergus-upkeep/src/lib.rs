//! Check, mark, verify and roll back the state of a project.
//!
//! [`State`] holds the published documents of a project, checks and marks their version
//! (MG-REQ-1541). [`references`] lists the secret references of the files of a project
//! (MG-REQ-1008). [`audit_chain`] and [`environment_chain`] walk the hash chains
//! (MG-REQ-1054). [`verify`] checks a copy made while Mergus was stopped (MG-REQ-1551).
//! [`roll_back`] moves the pointer of an environment back to the first earlier manifest never
//! withdrawn, which [`find_rollback`] finds (MG-REQ-1226). [`Declaring`] drafts the declaration of a
//! table (MG-REQ-0609) and [`Renaming`] gives a loaded one another name (MG-REQ-0390). [`diff`]
//! compares the current manifests of two environments (MG-REQ-1221), with the [`ChangeClass`] that
//! [`change_classes`] gives each table (MG-REQ-1204.3).

#![forbid(unsafe_code)]

mod chains;
mod change;
mod copy;
mod declaring;
mod diff;
mod error;
mod finding;
mod moving;
mod references;
mod rename;
mod renaming;
mod rollback;
mod state;
mod tables;
mod verify;

use mergus_ports::{Database, FileSystem};

pub use chains::{audit_chain, environment_chain};
pub use change::{ChangeClass, ManifestSchema, change_classes};
pub use copy::{PROJECT, missing_project};
pub use declaring::{
    Ambiguous, AmendedLine, DeclareError, Declaring, Drafted, DraftedFile, NOT_DRAFTED,
};
pub use diff::{DiffError, DiffPorts, DiffProject, diff};
pub use error::UpkeepError;
pub use moving::{
    Copied, MoveError, Moving, NOT_MOVED, ProjectMove, Side, former, hold_writers, left_behind,
    moved_project, moved_since, remembered, set_catalog, used,
};
pub use references::references;
pub use rename::{Rename, RenameError, Renamed, RenamedFile, RenamedLine};
pub use renaming::{NOT_RENAMED, RenameTold, Renaming, RenamingError, RowsCopied};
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
    /// The DuckDB that opens operations; `None` leaves them alone.
    pub ops_database: Option<&'a dyn Database>,
}
