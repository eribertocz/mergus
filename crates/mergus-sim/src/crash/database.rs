//! A database whose statements are crash points of a [`SimCrash`]: a connection that fails
//! or is dropped before or after a statement or a commit (MG-REQ-0128).

use std::path::Path;
use std::sync::Arc;

use arrow::record_batch::RecordBatch;
use mergus_ports::{
    CancelToken, Database, DatabaseConnection, DatabaseLocation, DuckLakeAccess, DuckLakeCatalog,
    Extension, LoadedExtension, MacroRun, PortError, PostgresSource, Resources, ResultColumn,
    SessionLimit, SessionLock, SqlText, SqlValue,
};

use super::SimCrash;
use crate::fault::CrashPoint;

/// A database whose connections take the steps of a [`SimCrash`]. A statement is the crash
/// point [`CrashPoint::DatabaseExecute`], or [`CrashPoint::DatabaseCommit`] when it is a
/// `COMMIT`; creating a table and attaching a DuckLake catalog are statements too, and
/// `append_arrow` is [`CrashPoint::DatabaseAppend`]. Once the process is dead every call
/// fails; the caller drops its connections, which rolls back what they had not committed.
pub struct CrashingDatabase {
    inner: Arc<dyn Database>,
    crash: Arc<SimCrash>,
}

impl CrashingDatabase {
    /// Returns `inner`, whose connections take the steps of `crash`.
    #[must_use]
    pub fn new(inner: Arc<dyn Database>, crash: Arc<SimCrash>) -> Self {
        Self { inner, crash }
    }

    fn wrap(&self, inner: Box<dyn DatabaseConnection>) -> Box<dyn DatabaseConnection> {
        Box::new(CrashingConnection {
            inner,
            crash: Arc::clone(&self.crash),
        })
    }
}

impl Database for CrashingDatabase {
    fn connect(
        &self,
        location: &DatabaseLocation,
    ) -> Result<Box<dyn DatabaseConnection>, PortError> {
        self.crash.enter("connect")?;
        Ok(self.wrap(self.inner.connect(location)?))
    }

    fn connect_files(&self, location: &Path) -> Result<Box<dyn DatabaseConnection>, PortError> {
        self.crash.enter("connect")?;
        Ok(self.wrap(self.inner.connect_files(location)?))
    }

    fn spilling_to(&self, dir: &Path) -> Option<Box<dyn Database>> {
        let inner = self.inner.spilling_to(dir)?;
        Some(Box::new(Self::new(
            Arc::from(inner),
            Arc::clone(&self.crash),
        )))
    }

    fn resources(&self) -> Result<Option<Resources>, PortError> {
        self.inner.resources()
    }

    fn limited_to(&self, limit: SessionLimit) -> Option<Box<dyn Database>> {
        let inner = self.inner.limited_to(limit)?;
        Some(Box::new(Self::new(
            Arc::from(inner),
            Arc::clone(&self.crash),
        )))
    }

    fn session_limit(&self) -> Option<SessionLimit> {
        self.inner.session_limit()
    }

    fn run_macros(&self, script: &SqlText) -> Result<MacroRun, PortError> {
        self.crash.enter("macros")?;
        self.inner.run_macros(script)
    }
}

/// A connection of [`CrashingDatabase`].
struct CrashingConnection {
    inner: Box<dyn DatabaseConnection>,
    crash: Arc<SimCrash>,
}

/// The crash point of the statement `sql`.
fn point(sql: &str) -> CrashPoint {
    let first = sql.split_whitespace().next().unwrap_or_default();
    if first.eq_ignore_ascii_case("COMMIT") || first.eq_ignore_ascii_case("END") {
        CrashPoint::DatabaseCommit
    } else {
        CrashPoint::DatabaseExecute
    }
}

impl DatabaseConnection for CrashingConnection {
    fn interrupt_on(&mut self, cancel: &CancelToken) {
        self.inner.interrupt_on(cancel);
    }

    fn lock(&mut self, lock: &SessionLock) -> Result<(), PortError> {
        self.crash.enter("lock")?;
        self.inner.lock(lock)
    }

    fn connect_again(&mut self) -> Result<Box<dyn DatabaseConnection>, PortError> {
        Ok(Box::new(Self {
            inner: self.inner.connect_again()?,
            crash: Arc::clone(&self.crash),
        }))
    }

    fn execute(&mut self, sql: &SqlText, params: &[SqlValue]) -> Result<usize, PortError> {
        let inner = &mut self.inner;
        self.crash.write(point(sql.as_str()), sql.as_str(), || {
            inner.execute(sql, params)
        })
    }

    fn query_arrow(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
    ) -> Result<Vec<RecordBatch>, PortError> {
        self.crash.enter(sql.as_str())?;
        self.inner.query_arrow(sql, params)
    }

    fn query_arrow_each(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
        each: &mut dyn FnMut(RecordBatch) -> Result<(), PortError>,
    ) -> Result<(), PortError> {
        self.crash.enter(sql.as_str())?;
        self.inner.query_arrow_each(sql, params, each)
    }

    fn describe(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
    ) -> Result<Vec<ResultColumn>, PortError> {
        self.crash.enter(sql.as_str())?;
        self.inner.describe(sql, params)
    }

    fn create_empty_table(
        &mut self,
        schema: Option<&str>,
        table: &str,
        columns: &[ResultColumn],
    ) -> Result<(), PortError> {
        let inner = &mut self.inner;
        self.crash.write(CrashPoint::DatabaseExecute, table, || {
            inner.create_empty_table(schema, table, columns)
        })
    }

    fn append_arrow(&mut self, table: &str, batch: &RecordBatch) -> Result<(), PortError> {
        let inner = &mut self.inner;
        self.crash.write(CrashPoint::DatabaseAppend, table, || {
            inner.append_arrow(table, batch)
        })
    }

    fn attach_ducklake(&mut self, catalog: &DuckLakeCatalog) -> Result<(), PortError> {
        let inner = &mut self.inner;
        self.crash
            .write(CrashPoint::DatabaseExecute, "catalog attach", || {
                inner.attach_ducklake(catalog)
            })
    }

    fn attach_ducklake_encrypted(
        &mut self,
        catalog: &DuckLakeCatalog,
        access: &DuckLakeAccess,
    ) -> Result<(), PortError> {
        let inner = &mut self.inner;
        self.crash
            .write(CrashPoint::DatabaseExecute, "catalog attach", || {
                inner.attach_ducklake_encrypted(catalog, access)
            })
    }

    fn load_extension(&mut self, extension: Extension) -> Result<(), PortError> {
        self.crash.enter("load extension")?;
        self.inner.load_extension(extension)
    }

    fn loaded_extensions(&self) -> Vec<LoadedExtension> {
        self.inner.loaded_extensions()
    }

    fn attach_duckdb_file(&mut self, location: &Path) -> Result<(), PortError> {
        self.crash.enter("attach")?;
        self.inner.attach_duckdb_file(location)
    }

    fn attach_postgres(&mut self, source: &PostgresSource) -> Result<(), PortError> {
        self.crash.enter("attach")?;
        self.inner.attach_postgres(source)
    }

    fn detach(&mut self, alias: &str) -> Result<(), PortError> {
        self.crash.enter("detach")?;
        self.inner.detach(alias)
    }
}
