//! The tests that prove a lease dead (MG-REQ-0734.4).

use std::path::Path;

use mergus_catalog::{CatalogStore, Lease, LeaseFound, LeaseVersion};
use mergus_ports::{Clock, FileSystem, Timestamp};

use super::{GRACE, LeaseError, Taker};
use crate::run::scratch_dir;

/// Whether the lease `lease` is dead by the first test of MG-REQ-0734.4: it was taken on this
/// machine for this project, and the run lock of its run exists and can be taken.
pub(super) fn proven_dead(files: &dyn FileSystem, taker: &Taker, lease: &Lease) -> bool {
    if lease.host != taker.host || Path::new(&lease.project) != taker.project {
        return false;
    }
    let lock = scratch_dir(&taker.project, &lease.run_id).with_extension("lock");
    matches!(files.lock_existing(&lock), Ok(Some(_)))
}

/// Whether a reader that does not take the lease counts `found` live (MG-REQ-0734.4): unless
/// the first test proves it dead, or its `expires_at` is more than 90 seconds past by `now`.
#[must_use]
pub fn live_for_reader(
    files: &dyn FileSystem,
    reader: &Taker,
    found: &LeaseFound,
    now: Timestamp,
) -> Option<Lease> {
    let LeaseFound::Held(lease, _) = found else {
        return None;
    };
    let grace = i128::try_from(GRACE.as_nanos()).unwrap_or(i128::MAX);
    let stale = now.unix_nanos() > lease.expires_at.unix_nanos().saturating_add(grace);
    (!stale && !proven_dead(files, reader, lease)).then(|| lease.clone())
}

/// The second test of MG-REQ-0734.4: `lease` is past its `expires_at` by this clock, and still
/// at `version` 90 seconds later.
pub(super) fn expired_and_unchanged(
    catalog: &CatalogStore<'_>,
    clock: &dyn Clock,
    environment: &str,
    lease: &Lease,
    version: &LeaseVersion,
) -> Result<bool, LeaseError> {
    if clock.now() <= lease.expires_at {
        return Ok(false);
    }
    clock.sleep(GRACE);
    Ok(match catalog.read_lease(clock, environment)? {
        LeaseFound::Held(_, again) | LeaseFound::Unreadable(again) => &again == version,
        LeaseFound::Absent => false,
    })
}
