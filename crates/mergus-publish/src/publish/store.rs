//! The store a publication commits in (MG-REQ-0906): the adapter of gold, and what goes in its one
//! commit beside the tables.

use std::collections::BTreeMap;

use mergus_adapter::{AdapterError, StorageAdapter, VersionRef};
use mergus_adapter_ducklake::{Beside, DuckLakeAdapter, IntermediateTables, Left, StoredRow};

/// The adapter of the store, which commits the tables written and what goes with them at once.
pub trait PublicationStore: StorageAdapter {
    /// Leaves `beside` in the next commit.
    fn beside(&mut self, beside: Beside);

    /// The last publication of `environment` that the store holds.
    ///
    /// # Errors
    ///
    /// Fails when the store cannot be read.
    fn left(&self, environment: &str) -> Result<Option<Left>, AdapterError>;

    /// The fingerprint of each result that the store holds, by its table as a manifest names it
    /// (MG-REQ-0531.1).
    ///
    /// # Errors
    ///
    /// Fails when the store cannot be read.
    fn stored(&self) -> Result<BTreeMap<String, String>, AdapterError>;

    /// Takes the publication `manifest_id` of `environment` out of the store: its manifest is
    /// never written.
    ///
    /// # Errors
    ///
    /// Fails when the store cannot be written.
    fn withdraw(&mut self, environment: &str, manifest_id: &str) -> Result<(), AdapterError>;

    /// Whether the table stored as `physical` holds at `version` the data it held at the version
    /// `since`, so that its `data_token` there is still `since` (MG-REQ-1209.1).
    ///
    /// # Errors
    ///
    /// Fails when the changes of the table cannot be read.
    fn unchanged_since(
        &self,
        physical: &str,
        since: &VersionRef,
        version: &VersionRef,
    ) -> Result<bool, AdapterError>;
}

impl PublicationStore for DuckLakeAdapter {
    fn beside(&mut self, beside: Beside) {
        Self::beside(self, beside);
    }

    fn left(&self, environment: &str) -> Result<Option<Left>, AdapterError> {
        Self::left(self, environment)
    }

    fn stored(&self) -> Result<BTreeMap<String, String>, AdapterError> {
        let rows = IntermediateTables::on(self.session().clone()).rows()?;
        let rows = rows.into_iter().filter(StoredRow::has_table);
        Ok(rows.map(|row| (row.physical, row.fingerprint)).collect())
    }

    fn withdraw(&mut self, environment: &str, manifest_id: &str) -> Result<(), AdapterError> {
        Self::withdraw(self, environment, manifest_id)
    }

    fn unchanged_since(
        &self,
        physical: &str,
        since: &VersionRef,
        version: &VersionRef,
    ) -> Result<bool, AdapterError> {
        Self::unchanged_since(self, physical, since, version)
    }
}
