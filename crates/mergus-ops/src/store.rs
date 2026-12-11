//! The ops database `ops.duckdb`: opened, and its schema, tables and contract row created
//! when missing (MG-REQ-0278).

use arrow::array::{Array, StringArray};
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, FileSystem, PortError, SqlValue,
    quote_identifier,
};

use crate::error::OpsError;
use crate::settings::OpsSettings;
use crate::tables::{
    CONTRACT, CONTRACT_TABLE, CONTRACT_VERSION, SCHEMA, TABLES, create_statement, qualified,
};

/// An open connection to the ops database. Only `mergus-ops` writes it (MG-REQ-0278.3).
pub struct OpsStore {
    path: String,
    connection: Box<dyn DatabaseConnection>,
}

impl OpsStore {
    /// Opens `ops.duckdb` in the ops directory of `settings` through `database`, creating the
    /// directory, the file, the schema `ops`, every table and the one row of `ops.contract`
    /// when they are missing (MG-REQ-0278.2).
    ///
    /// # Errors
    ///
    /// Fails with [`OpsError::File`] when the directory cannot be created, and with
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
        let location = settings.database();
        let path = location.display().to_string();
        let connection = database
            .connect(&DatabaseLocation::File(location))
            .map_err(|source| OpsError::Database {
                path: path.clone(),
                source,
            })?;
        let mut store = Self { path, connection };
        store.create()?;
        Ok(store)
    }

    /// Creates the schema, the tables and the contract row when they are missing. The
    /// catalog of `ops.duckdb` is also named `ops`, so the connection then uses the schema
    /// `ops` of its own catalog, and names the tables without a schema.
    fn create(&mut self) -> Result<(), OpsError> {
        let catalog = self.catalog()?;
        let schema = quote_identifier(SCHEMA);
        let name = format!("{catalog}.{schema}");
        // sql: identifiers quoted by quote_identifier
        self.execute(&format!("CREATE SCHEMA IF NOT EXISTS {name}"), &[])?;
        // sql: identifiers quoted by quote_identifier
        self.execute(&format!("USE {catalog}.{schema}"), &[])?;
        for table in &TABLES {
            self.execute(&create_statement(table), &[])?;
        }
        let contract = qualified(&CONTRACT_TABLE);
        let params = [
            SqlValue::Text(CONTRACT.to_owned()),
            SqlValue::Text(CONTRACT_VERSION.to_owned()),
        ];
        let sql = format!(
            // sql: identifiers quoted by quote_identifier
            "INSERT INTO {contract} SELECT ?, ? WHERE NOT EXISTS (SELECT 1 FROM {contract})"
        );
        self.execute(&sql, &params).map(|_| ())
    }

    /// The quoted name of the database the connection opened.
    fn catalog(&mut self) -> Result<String, OpsError> {
        let batches = self
            .connection
            .query_arrow("SELECT current_database()", &[])
            .map_err(|source| self.failed(source))?;
        batches
            .first()
            .and_then(|batch| batch.column(0).as_any().downcast_ref::<StringArray>())
            .filter(|column| !column.is_empty() && column.is_valid(0))
            .map(|column| quote_identifier(column.value(0)))
            .ok_or_else(|| self.failed(PortError::Failed("no current database".to_owned())))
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
    pub fn execute(&mut self, sql: &str, params: &[SqlValue]) -> Result<usize, OpsError> {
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
