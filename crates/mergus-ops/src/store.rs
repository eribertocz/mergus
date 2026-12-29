//! The ops database `ops.duckdb`: opened, its state version checked, and its schema, tables
//! and contract rows created when missing (MG-REQ-0278, MG-REQ-1541.4).

use arrow::array::StringArray;
use mergus_contracts::names::STATE_VERSION;
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, FileSystem, PortError, SqlText, SqlValue,
    message, quote_identifier, sql,
};

use crate::error::OpsError;
use crate::settings::OpsSettings;
use crate::tables::{
    CONTRACT, CONTRACT_TABLE, CONTRACT_VERSION, SCHEMA, STATE, TABLES, create_statement, qualified,
};

/// An open connection to the ops database. Only `mergus-ops` writes it (MG-REQ-0278.3).
pub struct OpsStore {
    path: String,
    connection: Box<dyn DatabaseConnection>,
}

/// The state version of the ops database of `settings`, read without writing to it: `0` when it
/// has none, and `None` when the database does not exist or holds nothing yet (MG-REQ-1541.4).
///
/// # Errors
///
/// Fails with [`OpsError::File`] when the file cannot be looked for, and with
/// [`OpsError::Database`] when it cannot be opened or read.
pub fn ops_state(
    database: &dyn Database,
    files: &dyn FileSystem,
    settings: &OpsSettings,
) -> Result<Option<u32>, OpsError> {
    let location = settings.database();
    let path = location.display().to_string();
    let exists = files.exists(&location).map_err(|source| OpsError::File {
        path: path.clone(),
        source,
    })?;
    if !exists {
        return Ok(None);
    }
    OpsStore::connect(database, settings)?.state()
}

impl OpsStore {
    /// Opens `ops.duckdb` in the ops directory of `settings` through `database`, creating the
    /// directory, the file, the schema `ops`, every table and the rows of `ops.contract`
    /// when they are missing (MG-REQ-0278.2).
    ///
    /// # Errors
    ///
    /// Fails with [`OpsError::File`] when the directory cannot be created, with
    /// [`OpsError::StateVersion`] when the database is of another state version than the
    /// binary, which then writes nothing to it (MG-REQ-1546.2), and with
    /// [`OpsError::Database`] when the database cannot be opened or written, such as when
    /// another process holds it.
    pub fn open(
        database: &dyn Database,
        files: &dyn FileSystem,
        settings: &OpsSettings,
    ) -> Result<Self, OpsError> {
        files
            .create_dir_all(&settings.dir)
            .map_err(|source| OpsError::File {
                path: settings.dir.display().to_string(),
                source,
            })?;
        let mut store = Self::connect(database, settings)?;
        if let Some(found) = store.state()?.filter(|found| *found != STATE_VERSION) {
            return Err(OpsError::StateVersion {
                path: store.path,
                found,
                binary: STATE_VERSION,
            });
        }
        store.create()?;
        Ok(store)
    }

    /// Connects to `ops.duckdb` in the ops directory of `settings`.
    fn connect(database: &dyn Database, settings: &OpsSettings) -> Result<Self, OpsError> {
        let location = settings.database();
        let path = location.display().to_string();
        let connection = database
            .connect(&DatabaseLocation::File(location))
            .map_err(|source| OpsError::Database {
                path: path.clone(),
                source,
            })?;
        Ok(Self { path, connection })
    }

    /// Creates the schema, the missing tables and the rows of the contract. The catalog of
    /// `ops.duckdb` is also named `ops`, so the connection then uses the schema `ops` of its own
    /// catalog, and names the tables without a schema.
    fn create(&mut self) -> Result<(), OpsError> {
        let catalog = self.catalog()?;
        let schema = quote_identifier(SCHEMA);
        let name = sql!("{catalog}.{schema}", catalog, schema);
        self.execute(&sql!("CREATE SCHEMA IF NOT EXISTS {name}", name), &[])?;
        self.execute(&sql!("USE {catalog}.{schema}", catalog, schema), &[])?;
        for table in &TABLES {
            self.execute(&create_statement(table), &[])?;
        }
        let contract = qualified(&CONTRACT_TABLE);
        let params = [
            SqlValue::Text(CONTRACT.to_owned()),
            SqlValue::Text(CONTRACT_VERSION.to_owned()),
            SqlValue::Text(STATE.to_owned()),
            SqlValue::Text(STATE_VERSION.to_string()),
        ];
        let sql = sql!(
            "INSERT INTO {contract} SELECT * FROM (VALUES (?, ?), (?, ?)) \
             WHERE NOT EXISTS (SELECT 1 FROM {contract})",
            contract
        );
        self.execute(&sql, &params).map(|_| ())
    }

    /// The state version of the database: `0` when `ops.contract` has rows and none of it, and
    /// `None` when that table is missing or empty, as in a database whose creation was cut
    /// short (MG-REQ-1541.4).
    fn state(&mut self) -> Result<Option<u32>, OpsError> {
        let tables = sql!(
            "SELECT table_name FROM information_schema.tables \
             WHERE table_catalog = current_database() AND table_schema = ? AND table_name = ?"
        );
        let named = [SCHEMA, CONTRACT_TABLE.name].map(|name| SqlValue::Text(name.to_owned()));
        if self.texts(&tables, &named)?.is_empty() {
            return Ok(None);
        }
        let catalog = self.catalog()?;
        let schema = quote_identifier(SCHEMA);
        let contract = qualified(&CONTRACT_TABLE);
        let versions = sql!(
            "SELECT CASE WHEN contract = ? THEN version ELSE '0' END \
             FROM {catalog}.{schema}.{contract}",
            catalog,
            schema,
            contract
        );
        let found = self.texts(&versions, &[SqlValue::Text(STATE.to_owned())])?;
        Ok(found
            .iter()
            .map(|version| version.parse().unwrap_or(0))
            .max())
    }

    /// The texts of the first column of the rows of `sql` with `params`.
    fn texts(&mut self, sql: &SqlText, params: &[SqlValue]) -> Result<Vec<String>, OpsError> {
        let batches = self
            .connection
            .query_arrow(sql, params)
            .map_err(|source| self.failed(source))?;
        Ok(batches
            .iter()
            .filter_map(|batch| batch.column(0).as_any().downcast_ref::<StringArray>())
            .flat_map(|column| column.iter().flatten().map(str::to_owned))
            .collect())
    }

    /// The quoted name of the database the connection opened.
    fn catalog(&mut self) -> Result<SqlText, OpsError> {
        self.texts(&sql!("SELECT current_database()"), &[])?
            .first()
            .map(|name| quote_identifier(name))
            .ok_or_else(|| self.failed(PortError::Failed(message!("ops-no-current-database"))))
    }

    /// The connection, for the loader, retention and tests.
    pub fn connection(&mut self) -> &mut dyn DatabaseConnection {
        self.connection.as_mut()
    }

    /// Runs `sql` with `params`.
    ///
    /// # Errors
    ///
    /// Fails with [`OpsError::Database`] when the statement fails.
    pub fn execute(&mut self, sql: &SqlText, params: &[SqlValue]) -> Result<usize, OpsError> {
        self.connection
            .execute(sql, params)
            .map_err(|source| self.failed(source))
    }

    /// The error of `source` on this database.
    pub(crate) fn failed(&self, source: PortError) -> OpsError {
        OpsError::Database {
            path: self.path.clone(),
            source,
        }
    }
}
