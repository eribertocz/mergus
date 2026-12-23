//! The one connection where a DuckLake catalog is attached, shared by the adapter and every
//! reader of the same publication.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use mergus_adapter::AdapterError;
use mergus_ports::{Database, DatabaseConnection, DatabaseLocation, DuckLakeCatalog};

use crate::error::port;

/// An in-memory DuckDB connection where one DuckLake catalog is attached, once. Its clones
/// share the connection, so the adapter and the readers that borrow it never attach the same
/// catalog twice (a DuckDB catalog file cannot be opened twice at once on every platform).
#[derive(Clone)]
pub struct DuckLakeSession {
    connection: Arc<Mutex<Box<dyn DatabaseConnection>>>,
    alias: String,
}

impl DuckLakeSession {
    /// Opens an in-memory connection of `database` and attaches `catalog` to it.
    ///
    /// # Errors
    ///
    /// Returns [`AdapterError::Storage`] when the connection cannot be opened or the catalog
    /// cannot be attached.
    pub fn open(database: &dyn Database, catalog: &DuckLakeCatalog) -> Result<Self, AdapterError> {
        let mut connection = database
            .connect(&DatabaseLocation::InMemory)
            .map_err(port)?;
        connection.attach_ducklake(catalog).map_err(port)?;
        Ok(Self::on(connection, &catalog.alias))
    }

    /// The session of `connection`, where a catalog is already attached as `alias`.
    #[must_use]
    pub fn on(connection: Box<dyn DatabaseConnection>, alias: &str) -> Self {
        Self {
            connection: Arc::new(Mutex::new(connection)),
            alias: alias.to_owned(),
        }
    }

    /// The connection, borrowed until the guard is dropped.
    pub fn connection(&self) -> MutexGuard<'_, Box<dyn DatabaseConnection>> {
        self.connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// The name the catalog is attached as.
    #[must_use]
    pub fn alias(&self) -> &str {
        &self.alias
    }
}
