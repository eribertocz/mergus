//! The gold of a run's publication: its DuckLake adapter is dropped once step 2 commits, so
//! that steps 3 and 4 can attach the same catalog (a DuckDB catalog file cannot be opened
//! twice at once on every platform), and opened again when a later step needs it.

use std::sync::Arc;

use mergus_adapter::{AdapterError, StorageAdapter};
use mergus_adapter_ducklake::DuckLakeAdapter;
use mergus_ports::{Clock, Database, DuckLakeCatalog};

use crate::GoldStorage;

/// The DuckLake adapter of the gold, open only while a step uses it.
pub(super) struct GoldLake<'a> {
    database: &'a dyn Database,
    catalog: DuckLakeCatalog,
    clock: Arc<dyn Clock>,
    open: Option<DuckLakeAdapter>,
}

impl<'a> GoldLake<'a> {
    /// The gold of `catalog` on `database`, already open as `adapter`.
    pub(super) fn new(
        database: &'a dyn Database,
        catalog: &DuckLakeCatalog,
        clock: Arc<dyn Clock>,
        adapter: DuckLakeAdapter,
    ) -> Self {
        Self {
            database,
            catalog: catalog.clone(),
            clock,
            open: Some(adapter),
        }
    }
}

impl GoldStorage for GoldLake<'_> {
    fn adapter(&mut self) -> Result<&mut dyn StorageAdapter, AdapterError> {
        let adapter = match self.open.take() {
            Some(adapter) => adapter,
            None => DuckLakeAdapter::open(self.database, &self.catalog, Arc::clone(&self.clock))?,
        };
        Ok(self.open.insert(adapter))
    }

    fn release(&mut self) {
        self.open = None;
    }
}
