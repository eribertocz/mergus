//! The one connection where a DuckLake catalog is attached, shared by the adapter and every
//! reader of the same publication.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use mergus_adapter::AdapterError;
use mergus_ports::{
    Database, DatabaseConnection, DuckLakeAccess, DuckLakeCatalog, PortError, SqlText, SqlValue,
    Writer, quote_identifier,
};
use serde_json::json;

use crate::error::port;
use crate::sql;
use crate::versions::RUN;
use crate::views::Named;
use crate::views::move_names;

/// An in-memory DuckDB connection where one DuckLake catalog is attached, once. Its clones
/// share the connection, so the adapter and the readers that borrow it never attach the same
/// catalog twice (each attach of an encrypted store or of one in PostgreSQL costs a connection).
#[derive(Clone)]
pub struct DuckLakeSession {
    connection: Arc<Mutex<Box<dyn DatabaseConnection>>>,
    alias: String,
    tables: SqlText,
    /// Who its versions say wrote them.
    writer: Option<Writer>,
    /// The staging table of each table written whole and not committed yet, by its name.
    stages: Arc<Mutex<BTreeMap<String, String>>>,
}

impl DuckLakeSession {
    /// Opens an in-memory connection of `database` and attaches `catalog` to it as `access`
    /// says.
    ///
    /// # Errors
    ///
    /// Returns [`AdapterError::Storage`] when the connection cannot be opened or the catalog
    /// cannot be attached.
    pub fn open(
        database: &dyn Database,
        catalog: &DuckLakeCatalog,
        access: &DuckLakeAccess,
    ) -> Result<Self, AdapterError> {
        let mut connection = database.connect_own().map_err(port)?;
        connection.attach_ducklake(catalog, access).map_err(port)?;
        Ok(Self::on(connection, catalog))
    }

    /// The session of `connection`, where `catalog` is already attached.
    #[must_use]
    pub fn on(connection: Box<dyn DatabaseConnection>, catalog: &DuckLakeCatalog) -> Self {
        Self {
            connection: Arc::new(Mutex::new(connection)),
            alias: catalog.alias.clone(),
            tables: catalog.tables(),
            writer: catalog.writer.clone(),
            stages: Arc::default(),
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

    /// Gives each physical table of `names` its name, at the version beside it, in one transaction
    /// (MG-REQ-0544.1).
    ///
    /// # Errors
    ///
    /// Fails as the database does; then no name moved.
    pub fn name_tables<'n>(
        &self,
        names: impl IntoIterator<Item = (&'n str, &'n str, &'n str)>,
    ) -> Result<(), AdapterError> {
        let names: Vec<Named> = names
            .into_iter()
            .map(|(name, physical, version)| Named {
                name: name.to_owned(),
                physical: physical.to_owned(),
                version: version.parse().ok(),
            })
            .collect();
        self.transaction("names", |connection| {
            move_names(connection, &self.alias, (&names, &BTreeSet::new()), &[])
        })
    }

    /// Where the rows of `table` are, quoted, when they were written and not committed yet: what the
    /// next commit puts in it (MG-REQ-0906.1).
    #[must_use]
    pub fn staged(&self, table: &str) -> Option<SqlText> {
        self.stages()
            .get(table)
            .map(|stage| quote_identifier(stage))
    }

    /// Runs `work` in a transaction whose version says that it did `what`, and who asked for it
    /// (MG-REQ-0552.1).
    ///
    /// # Errors
    ///
    /// As [`transaction`].
    pub(crate) fn transaction<T>(
        &self,
        what: &str,
        mut work: impl FnMut(&mut dyn DatabaseConnection) -> Result<T, AdapterError>,
    ) -> Result<T, AdapterError> {
        let signed = self.writer.as_ref();
        let signed = signed.map(|writer| signature(&self.alias, writer, what));
        transaction(self.connection().as_mut(), |connection| {
            if let Some((sign, values)) = &signed {
                connection.execute(sign, values).map_err(port)?;
            }
            work(connection)
        })
    }

    /// The staging tables of the session.
    pub(crate) fn stages(&self) -> MutexGuard<'_, BTreeMap<String, String>> {
        self.stages.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The tables of the catalog itself, quoted.
    pub(crate) fn tables(&self) -> &SqlText {
        &self.tables
    }
}

/// The statement, with its values, that says of the open transaction on the catalog attached as
/// `alias` that `writer` asked for it and that it did `what`: its version keeps both
/// (MG-REQ-0552.1).
#[must_use]
pub fn signature(alias: &str, writer: &Writer, what: &str) -> (SqlText, [SqlValue; 3]) {
    let run = json!({ RUN: writer.run_id }).to_string();
    let values = [&writer.who, what, &run].map(|it| SqlValue::Text((*it).to_owned()));
    (sql::sign(alias), values)
}

/// How many times a transaction that other writers stopped is tried (MG-REQ-0532.4). Each try
/// already waits for them inside the database.
const TRIES: usize = 5;

/// Runs `work` in a transaction of `connection`, committed when it succeeds and rolled back
/// when it fails. One that met other writers is run again whole, up to [`TRIES`] times.
///
/// # Errors
///
/// Returns the failure of the last try; nothing of it was written.
fn transaction<T>(
    connection: &mut dyn DatabaseConnection,
    mut work: impl FnMut(&mut dyn DatabaseConnection) -> Result<T, AdapterError>,
) -> Result<T, AdapterError> {
    let mut left = TRIES;
    loop {
        left -= 1;
        connection.execute(&sql::BEGIN, &[]).map_err(port)?;
        let done = work(connection).and_then(|done| {
            connection.execute(&sql::COMMIT, &[]).map_err(port)?;
            Ok(done)
        });
        let Err(error) = done else {
            return done;
        };
        // The transaction already failed; the rollback only releases it.
        let _ = connection.execute(&sql::ROLLBACK, &[]);
        if left == 0 || !met(&error) {
            return Err(error);
        }
    }
}

/// Whether other writers of the store caused `error`.
fn met(error: &AdapterError) -> bool {
    matches!(
        error.cause::<PortError>(),
        Some(PortError::Contended { .. })
    )
}
