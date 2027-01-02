//! A `Database` that logs every call.

use std::sync::{Arc, Mutex};

use arrow::array::RecordBatch;
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, DuckLakeAccess, DuckLakeCatalog, Extension,
    LoadedExtension, PortError, SqlText, SqlValue,
};
use mergus_sim::{DatabaseFaults, SimDatabase};

/// A `Database` that logs the SQL of every call of its connections, then delegates.
#[derive(Clone)]
pub(super) struct Logged {
    pub(super) inner: SimDatabase,
    pub(super) log: Arc<Mutex<Vec<String>>>,
}

#[cfg(test)]
impl Logged {
    pub(super) fn new() -> Self {
        Self {
            inner: SimDatabase::new(1, DatabaseFaults::default()),
            log: Arc::default(),
        }
    }

    pub(super) fn take_log(&self) -> Vec<String> {
        std::mem::take(&mut *self.log.lock().unwrap())
    }
}

#[cfg(test)]
impl Database for Logged {
    fn connect(
        &self,
        location: &DatabaseLocation,
    ) -> Result<Box<dyn DatabaseConnection>, PortError> {
        Ok(Box::new(LoggedConnection {
            inner: self.inner.connect(location)?,
            log: Arc::clone(&self.log),
        }))
    }
}

pub(super) struct LoggedConnection {
    pub(super) inner: Box<dyn DatabaseConnection>,
    pub(super) log: Arc<Mutex<Vec<String>>>,
}

#[cfg(test)]
impl LoggedConnection {
    fn push(&self, entry: String) {
        self.log.lock().unwrap().push(entry);
    }
}

#[cfg(test)]
impl DatabaseConnection for LoggedConnection {
    fn connect_again(&mut self) -> Result<Box<dyn DatabaseConnection>, PortError> {
        Ok(Box::new(Self {
            inner: self.inner.connect_again()?,
            log: Arc::clone(&self.log),
        }))
    }

    fn execute(&mut self, sql: &SqlText, params: &[SqlValue]) -> Result<usize, PortError> {
        self.push(sql.to_string());
        self.inner.execute(sql, params)
    }

    fn query_arrow(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
    ) -> Result<Vec<RecordBatch>, PortError> {
        self.push(sql.to_string());
        self.inner.query_arrow(sql, params)
    }

    fn append_arrow(&mut self, table: &str, batch: &RecordBatch) -> Result<(), PortError> {
        self.push(format!("append to {table}"));
        self.inner.append_arrow(table, batch)
    }

    fn attach_ducklake(
        &mut self,
        catalog: &DuckLakeCatalog,
        access: &DuckLakeAccess,
    ) -> Result<(), PortError> {
        self.push(format!("catalog {} attached", catalog.alias));
        self.inner.attach_ducklake(catalog, access)
    }

    fn load_extension(&mut self, extension: Extension) -> Result<(), PortError> {
        self.push(format!("extension {extension:?} loaded"));
        self.inner.load_extension(extension)
    }

    fn loaded_extensions(&self) -> Vec<LoadedExtension> {
        self.inner.loaded_extensions()
    }
}
