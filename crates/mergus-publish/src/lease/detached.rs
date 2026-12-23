//! A lease handed from its command to the finalizer that removes it (MG-REQ-1102.6).

use mergus_catalog::{CatalogStore, LeaseVersion};
use mergus_ports::Clock;

use super::LeaseError;

/// A lease its command no longer holds, that its finalizer removes.
#[derive(Debug)]
pub struct Detached {
    pub(super) environment: String,
    pub(super) version: LeaseVersion,
}

impl Detached {
    /// Removes the lease from `catalog` while it is still at the version its command wrote
    /// last (MG-REQ-0734.7).
    ///
    /// # Errors
    ///
    /// Fails with [`LeaseError::Catalog`] when the lease cannot be read or removed.
    pub fn release(&self, catalog: &CatalogStore<'_>, clock: &dyn Clock) -> Result<(), LeaseError> {
        catalog.remove_lease(clock, &self.environment, &self.version)?;
        Ok(())
    }
}
