//! A storage adapter in memory shared by the run's inputs and the test that reads it.

use std::sync::{Arc, Mutex};

use mergus_adapter::{
    AdapterError, BatchStream, Capabilities, PinRecipe, Retention, StorageAdapter, VersionRef,
    WriteMode,
};

use crate::inputs::memory::Memory;

/// A [`Memory`] that the test keeps a handle on.
#[derive(Clone, Default)]
pub struct Shared(pub Arc<Mutex<Memory>>);

#[cfg(test)]
impl Shared {
    /// The latest version, `None` before the first commit.
    pub fn version(&self) -> Option<VersionRef> {
        let commits = self.0.lock().unwrap().commits();
        (commits > 0).then(|| VersionRef::new(commits.to_string()))
    }

    /// The rows of `table` at the latest version.
    pub fn latest(&self, table: &str) -> arrow::array::RecordBatch {
        self.0.lock().unwrap().latest(table)
    }

    /// The number of commits.
    pub fn commits(&self) -> usize {
        self.0.lock().unwrap().commits()
    }

    /// Whether the latest version holds `table`.
    pub fn has(&self, table: &str) -> bool {
        let Some(version) = self.version() else {
            return false;
        };
        self.0.lock().unwrap().read_at(table, &version).is_ok()
    }
}

#[cfg(test)]
impl StorageAdapter for Shared {
    fn capabilities(&self) -> Capabilities {
        self.0.lock().unwrap().capabilities()
    }

    fn write(
        &mut self,
        table: &str,
        mode: WriteMode,
        data: BatchStream,
    ) -> Result<(), AdapterError> {
        self.0.lock().unwrap().write(table, mode, data)
    }

    fn commit(&mut self) -> Result<VersionRef, AdapterError> {
        self.0.lock().unwrap().commit()
    }

    fn discard(&mut self) -> Result<(), AdapterError> {
        self.0.lock().unwrap().discard()
    }

    fn pin_recipe(&self, table: &str, version: &VersionRef) -> Result<PinRecipe, AdapterError> {
        self.0.lock().unwrap().pin_recipe(table, version)
    }

    fn read_at(&self, table: &str, version: &VersionRef) -> Result<BatchStream, AdapterError> {
        self.0.lock().unwrap().read_at(table, version)
    }

    fn expire(&mut self, retention: &Retention) -> Result<(), AdapterError> {
        self.0.lock().unwrap().expire(retention)
    }
}
