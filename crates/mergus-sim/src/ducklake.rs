//! A DuckLake with catalog errors: a database, simulated or real, whose DuckLake catalogs
//! fail where a seed says.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{Arc, Mutex};

use arrow::record_batch::RecordBatch;
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, DuckLakeAccess, DuckLakeCatalog, Extension,
    LoadedExtension, MacroRun, Message, PortError, PostgresSource, ResultColumn, SqlText, SqlValue,
};

use crate::rng::{Rate, SimRng, lock};

/// The DuckLake faults to inject.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DuckLakeFaults {
    /// How often attaching a DuckLake catalog fails, and how often a statement fails while a
    /// DuckLake catalog is attached to its connection.
    pub catalog_error: Rate,
}

/// A database whose DuckLake catalogs fail: a [`crate::SimDatabase`], or the real database
/// that simulation scenarios publish gold through (MG-REQ-0128). Each statement, query, description,
/// table call and DuckLake attach of a connection draws one number, whatever the rate and
/// whether a catalog is attached, so the sequence depends only on the seed and the calls.
/// A failed attach attaches nothing. Every connection shares one generator.
#[derive(Clone)]
pub struct SimDuckLake {
    faults: DuckLakeFaults,
    rng: Arc<Mutex<SimRng>>,
    injected: Arc<Mutex<u64>>,
    database: Arc<dyn Database>,
}

impl std::fmt::Debug for SimDuckLake {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SimDuckLake")
            .field("faults", &self.faults)
            .field("injected", &self.injected())
            .finish_non_exhaustive()
    }
}

impl SimDuckLake {
    /// Returns `database` with the catalog errors of `faults`, drawn from `seed`.
    #[must_use]
    pub fn new(seed: u64, faults: DuckLakeFaults, database: impl Database + 'static) -> Self {
        Self {
            faults,
            rng: Arc::new(Mutex::new(SimRng::new(seed))),
            injected: Arc::default(),
            database: Arc::new(database),
        }
    }

    /// Returns how many catalog errors were injected so far.
    #[must_use]
    pub fn injected(&self) -> u64 {
        *lock(&self.injected)
    }

    fn connection(&self, inner: Box<dyn DatabaseConnection>) -> Box<dyn DatabaseConnection> {
        Box::new(DuckLakeConnection {
            inner,
            faults: self.faults,
            rng: Arc::clone(&self.rng),
            injected: Arc::clone(&self.injected),
            attached: BTreeSet::new(),
        })
    }
}

impl Database for SimDuckLake {
    fn connect(
        &self,
        location: &DatabaseLocation,
    ) -> Result<Box<dyn DatabaseConnection>, PortError> {
        Ok(self.connection(self.database.connect(location)?))
    }

    fn connect_files(&self, location: &Path) -> Result<Box<dyn DatabaseConnection>, PortError> {
        Ok(self.connection(self.database.connect_files(location)?))
    }

    fn run_macros(&self, script: &SqlText) -> Result<MacroRun, PortError> {
        self.database.run_macros(script)
    }
}

/// A connection of [`SimDuckLake`].
struct DuckLakeConnection {
    inner: Box<dyn DatabaseConnection>,
    faults: DuckLakeFaults,
    rng: Arc<Mutex<SimRng>>,
    injected: Arc<Mutex<u64>>,
    /// The aliases of the DuckLake catalogs attached to this connection.
    attached: BTreeSet<String>,
}

impl DuckLakeConnection {
    /// Draws the catalog error of one call on `what`; it applies when `attaching` or once a
    /// catalog is attached.
    fn catalog(&self, what: &str, attaching: bool) -> Result<(), PortError> {
        let hits = lock(&self.rng).hits(self.faults.catalog_error);
        if hits && (attaching || !self.attached.is_empty()) {
            let mut injected = lock(&self.injected);
            *injected = injected.saturating_add(1);
            return Err(PortError::Failed(Message::said(format!(
                "simulated DuckLake catalog error on {what}"
            ))));
        }
        Ok(())
    }
}

impl DatabaseConnection for DuckLakeConnection {
    fn connect_again(&mut self) -> Result<Box<dyn DatabaseConnection>, PortError> {
        Ok(Box::new(Self {
            inner: self.inner.connect_again()?,
            faults: self.faults,
            rng: Arc::clone(&self.rng),
            injected: Arc::clone(&self.injected),
            attached: self.attached.clone(),
        }))
    }

    fn execute(&mut self, sql: &SqlText, params: &[SqlValue]) -> Result<usize, PortError> {
        self.catalog(sql.as_str(), false)?;
        self.inner.execute(sql, params)
    }

    fn query_arrow(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
    ) -> Result<Vec<RecordBatch>, PortError> {
        self.catalog(sql.as_str(), false)?;
        self.inner.query_arrow(sql, params)
    }

    fn query_arrow_each(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
        each: &mut dyn FnMut(RecordBatch) -> Result<(), PortError>,
    ) -> Result<(), PortError> {
        self.catalog(sql.as_str(), false)?;
        self.inner.query_arrow_each(sql, params, each)
    }

    fn describe(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
    ) -> Result<Vec<ResultColumn>, PortError> {
        self.catalog(sql.as_str(), false)?;
        self.inner.describe(sql, params)
    }

    fn create_empty_table(
        &mut self,
        schema: Option<&str>,
        table: &str,
        columns: &[ResultColumn],
    ) -> Result<(), PortError> {
        self.catalog(table, false)?;
        self.inner.create_empty_table(schema, table, columns)
    }

    fn append_arrow(&mut self, table: &str, batch: &RecordBatch) -> Result<(), PortError> {
        self.catalog(table, false)?;
        self.inner.append_arrow(table, batch)
    }

    fn attach_ducklake(&mut self, catalog: &DuckLakeCatalog) -> Result<(), PortError> {
        self.catalog(&format!("catalog attach `{}`", catalog.alias), true)?;
        self.inner.attach_ducklake(catalog)?;
        self.attached.insert(catalog.alias.clone());
        Ok(())
    }

    fn attach_ducklake_encrypted(
        &mut self,
        catalog: &DuckLakeCatalog,
        access: &DuckLakeAccess,
    ) -> Result<(), PortError> {
        self.catalog(&format!("catalog attach `{}`", catalog.alias), true)?;
        self.inner.attach_ducklake_encrypted(catalog, access)?;
        self.attached.insert(catalog.alias.clone());
        Ok(())
    }

    fn load_extension(&mut self, extension: Extension) -> Result<(), PortError> {
        self.inner.load_extension(extension)
    }

    fn loaded_extensions(&self) -> Vec<LoadedExtension> {
        self.inner.loaded_extensions()
    }

    fn attach_duckdb_file(&mut self, location: &Path) -> Result<(), PortError> {
        self.inner.attach_duckdb_file(location)
    }

    fn attach_postgres(&mut self, source: &PostgresSource) -> Result<(), PortError> {
        self.inner.attach_postgres(source)
    }

    /// Detaches `alias`; once no DuckLake catalog is attached, statements no longer fail.
    fn detach(&mut self, alias: &str) -> Result<(), PortError> {
        self.inner.detach(alias)?;
        self.attached.remove(alias);
        Ok(())
    }
}
