//! What a command hands its finalizer: its lease, its scratch directory and its run lock,
//! removed after the journal load and the report, in that order (MG-REQ-1102.6).

use std::path::PathBuf;

use mergus_cycle::{RunError, WorkZone};
use mergus_publish::{Detached, gold_catalog};

use super::Output;
use crate::commands::error::CommandError;
use mergus_contracts::{Diagnostic, Told};

/// The lease of a command, in the gold at a location of the project at a root.
#[derive(Debug)]
struct KeptLease {
    root: PathBuf,
    location: String,
    lease: Detached,
}

/// What the finalizer removes after the report.
#[derive(Debug, Default)]
pub(crate) struct Handed {
    leases: Vec<KeptLease>,
    zones: Vec<WorkZone>,
}

impl Output<'_> {
    /// Hands the lease of the command, in the gold at `location` of the project at `root`,
    /// to the finalizer.
    pub(crate) fn keep_lease(&mut self, (root, location): (PathBuf, String), lease: Detached) {
        self.handed.leases.push(KeptLease {
            root,
            location,
            lease,
        });
    }

    /// Hands the scratch directory and the run lock of the command to the finalizer.
    pub(crate) fn keep_zone(&mut self, zone: WorkZone) {
        self.handed.zones.push(zone);
    }

    /// Whether the command holds a run lock already: it ran a run, whose lock its
    /// finalizer releases.
    pub(crate) fn holds_run_lock(&self) -> bool {
        !self.handed.zones.is_empty()
    }

    /// Removes the leases, then the scratch directories and the run locks (MG-REQ-1102.6);
    /// returns the warnings of what failed, each naming what it left behind.
    pub(super) fn hand_over_done(&mut self) -> Vec<Diagnostic> {
        let handed = std::mem::take(&mut self.handed);
        let mut left = Vec::new();
        for kept in handed.leases {
            let catalog = gold_catalog(self.files, &kept.root, &kept.location);
            if let Err(error) = kept.lease.release(&catalog, self.clock) {
                left.push(crate::commands::lease::removal(&error));
            }
        }
        for zone in handed.zones {
            for error in zone.finish(self.files) {
                left.push(left_behind(&error));
            }
        }
        left
    }

    /// Prints the warnings `left` for a person on standard error, with or without `--json`:
    /// after the journal load they are no event, since the stream ends with `run_finished`
    /// (MG-REQ-0709.2, MG-REQ-0260).
    pub(super) fn left_behind(&mut self, left: &[Diagnostic]) -> Result<(), CommandError> {
        left.iter().try_for_each(|warning| self.aside(warning))
    }
}

/// The warning of a step of the finalizer that failed after the journal load: what it left
/// behind (MG-REQ-0709.2).
fn left_behind(error: &RunError) -> Diagnostic {
    let failed = error
        .diagnostic()
        .unwrap_or_else(|_| Diagnostic::from(&CommandError::Unreadable(error.text())));
    Diagnostic {
        warning: true,
        ..failed
    }
}
