//! What a command hands its finalizer: its lease, its scratch directory and its run lock,
//! removed after the journal load and the report, in that order (MG-REQ-1102.6).

use mergus_cycle::{RunError, SharedLock, WorkZone};
use mergus_project::Warehouse;
use mergus_publish::{Detached, published_in};

use super::Output;
use crate::commands::error::CommandError;
use mergus_contracts::{Diagnostic, Told};

/// The lease of a command, in the published documents of a store.
#[derive(Debug)]
struct KeptLease {
    warehouse: Warehouse,
    lease: Detached,
    /// The lock of its run that another computer sees, freed after the lease.
    _shared: Option<SharedLock>,
}

/// What the finalizer removes after the report.
#[derive(Debug, Default)]
pub(crate) struct Handed {
    leases: Vec<KeptLease>,
    zones: Vec<WorkZone>,
}

impl Output<'_> {
    /// Hands the lease of the command, in the published documents of `warehouse`, to the finalizer.
    pub(crate) fn keep_lease(
        &mut self,
        warehouse: Warehouse,
        (lease, shared): (Detached, Option<SharedLock>),
    ) {
        self.handed.leases.push(KeptLease {
            warehouse,
            lease,
            _shared: shared,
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

    /// Hands over now what the command holds, before it takes it again.
    ///
    /// # Errors
    ///
    /// Fails when the warning of what it left behind cannot be written.
    pub(crate) fn hand_over(&mut self) -> Result<(), CommandError> {
        let left = self.hand_over_done();
        self.left_behind(&left)
    }

    /// Removes the leases, then the scratch directories and the run locks (MG-REQ-1102.6);
    /// returns the warnings of what failed, each naming what it left behind.
    pub(super) fn hand_over_done(&mut self) -> Vec<Diagnostic> {
        let handed = std::mem::take(&mut self.handed);
        let mut left = Vec::new();
        for kept in handed.leases {
            let catalog = published_in(self.files, &kept.warehouse);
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
