//! The ops database `ops.duckdb`: opened, migrated from an older `mergus_ops` version, and
//! its schema, tables and contract row created when missing (MG-REQ-0278, MG-REQ-1547).

use arrow::array::{Array, StringArray};
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, FileSystem, PortError, SqlText, SqlValue,
    message, quote_identifier, sql,
};

use crate::error::OpsError;
use crate::migrations::{Migration, missing};
use crate::settings::OpsSettings;
use crate::tables::{
    CONTRACT, CONTRACT_TABLE, CONTRACT_VERSION, SCHEMA, TABLES, create_statement, qualified,
};

/// One column of the schema `ops` as the database has it: its table, name, type and
/// whether it may be null.
type Present = (String, String, String, bool);

/// An open connection to the ops database. Only `mergus-ops` writes it (MG-REQ-0278.3).
pub struct OpsStore {
    path: String,
    connection: Box<dyn DatabaseConnection>,
}

/// The `mergus_ops` version of the ops database of `settings`, read without writing to it;
/// `None` when it does not exist or has no `ops.contract` row (MG-REQ-1547).
///
/// # Errors
///
/// Fails with [`OpsError::File`] when the file cannot be looked for, and with
/// [`OpsError::Database`] when it cannot be opened or read.
pub fn ops_version(
    database: &dyn Database,
    files: &dyn FileSystem,
    settings: &OpsSettings,
) -> Result<Option<String>, OpsError> {
    let location = settings.database();
    let path = location.display().to_string();
    let exists = files.exists(&location).map_err(|source| OpsError::File {
        path: path.clone(),
        source,
    })?;
    if !exists {
        return Ok(None);
    }
    let mut store = OpsStore::connect(database, settings)?;
    let catalog = store.catalog()?;
    let present = store.columns()?;
    store.version(&catalog, &present)
}

/// Copies the ops database of `settings`, of the version `found`, to
/// [`OpsSettings::database_backup`] before its migrations (MG-REQ-1547.1).
fn copy(files: &dyn FileSystem, settings: &OpsSettings, found: &str) -> Result<(), OpsError> {
    let source = settings.database();
    let backup = settings.database_backup(found);
    let failed = |path: &std::path::Path| {
        let path = path.display().to_string();
        move |source| OpsError::File { path, source }
    };
    let bytes = files.read(&source).map_err(failed(&source))?;
    if let Some(parent) = backup.parent() {
        files.create_dir_all(parent).map_err(failed(parent))?;
    }
    files.write(&backup, &bytes).map_err(failed(&backup))
}

impl OpsStore {
    /// Opens `ops.duckdb` in the ops directory of `settings` through `database`, creating the
    /// directory, the file, the schema `ops`, every table and the one row of `ops.contract`
    /// when they are missing (MG-REQ-0278.2). A database of an older `mergus_ops` version is
    /// copied to [`OpsSettings::database_backup`], then migrated in one transaction
    /// (MG-REQ-1547.1).
    ///
    /// # Errors
    ///
    /// Fails with [`OpsError::File`] when the directory cannot be created or the copy cannot
    /// be made, with [`OpsError::NewerDatabase`] when the database is newer than the binary,
    /// which then writes nothing to it (MG-REQ-1547.3), with [`OpsError::UnknownVersion`]
    /// when no migration reads its version, with [`OpsError::Shape`] when a table has another
    /// shape than its version defines (MG-REQ-1547.2), and with [`OpsError::Database`] when
    /// the database cannot be opened or written, such as when another process holds it.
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
        let catalog = store.catalog()?;
        let present = store.columns()?;
        if let Some(found) = store.version(&catalog, &present)? {
            let chain = missing(&store.path, &found)?;
            if !chain.is_empty() {
                // The checkpoint writes every committed change into the file and empties
                // its write-ahead log, and the file is copied with no connection open: some
                // systems refuse to read a file a connection holds.
                store.execute(&sql!("CHECKPOINT"), &[])?;
                drop(store);
                copy(files, settings, &found)?;
                store = Self::connect(database, settings)?;
                store.migrate(&chain)?;
            }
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

    /// Checks the shape of every table the database has, then creates the schema, the missing
    /// tables and the contract row. The catalog of `ops.duckdb` is also named `ops`, so the
    /// connection then uses the schema `ops` of its own catalog, and names the tables without
    /// a schema.
    fn create(&mut self) -> Result<(), OpsError> {
        let catalog = self.catalog()?;
        let schema = quote_identifier(SCHEMA);
        let present = self.columns()?;
        self.check_shapes(&present)?;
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
        ];
        let sql = sql!(
            "INSERT INTO {contract} SELECT ?, ? WHERE NOT EXISTS (SELECT 1 FROM {contract})",
            contract
        );
        self.execute(&sql, &params).map(|_| ())
    }

    /// Applies `chain` and names [`CONTRACT_VERSION`] in `ops.contract`, in one transaction
    /// rolled back when a statement fails (MG-REQ-1547.1).
    fn migrate(&mut self, chain: &[Migration]) -> Result<(), OpsError> {
        let catalog = self.catalog()?;
        let schema = quote_identifier(SCHEMA);
        self.execute(&sql!("USE {catalog}.{schema}", catalog, schema), &[])?;
        self.execute(&sql!("BEGIN TRANSACTION"), &[])?;
        match self.apply(chain) {
            Ok(()) => self.execute(&sql!("COMMIT"), &[]).map(|_| ()),
            Err(error) => {
                let _ = self.execute(&sql!("ROLLBACK"), &[]);
                Err(error)
            }
        }
    }

    /// Runs the statements of `chain` in order, then names [`CONTRACT_VERSION`].
    fn apply(&mut self, chain: &[Migration]) -> Result<(), OpsError> {
        for migration in chain {
            for statement in migration.statements {
                self.execute(statement, &[])?;
            }
        }
        let contract = qualified(&CONTRACT_TABLE);
        let sql = sql!(
            "UPDATE {contract} SET version = ? WHERE contract = ?",
            contract
        );
        let params = [
            SqlValue::Text(CONTRACT_VERSION.to_owned()),
            SqlValue::Text(CONTRACT.to_owned()),
        ];
        self.execute(&sql, &params).map(|_| ())
    }

    /// Refuses a table of the contract that exists with other columns, types or nullability
    /// than the contract defines, in order (MG-REQ-1547.2).
    fn check_shapes(&self, present: &[Present]) -> Result<(), OpsError> {
        for table in &TABLES {
            let found: Vec<(&str, &str, bool)> = present
                .iter()
                .filter(|(name, ..)| name == table.name)
                .map(|(_, column, kind, nullable)| (column.as_str(), kind.as_str(), *nullable))
                .collect();
            let kinds: Vec<SqlText> = table.columns.iter().map(|c| c.kind.sql_type()).collect();
            let expected: Vec<(&str, &str, bool)> = table
                .columns
                .iter()
                .zip(&kinds)
                .map(|(column, kind)| (column.name, kind.as_str(), column.nullable))
                .collect();
            if !found.is_empty() && found != expected {
                return Err(OpsError::Shape {
                    path: self.path.clone(),
                    table: table.name.to_owned(),
                    version: CONTRACT_VERSION.to_owned(),
                });
            }
        }
        Ok(())
    }

    /// The version of the row of `ops.contract`, `None` when the table or the row is missing.
    fn version(
        &mut self,
        catalog: &SqlText,
        present: &[Present],
    ) -> Result<Option<String>, OpsError> {
        if !present
            .iter()
            .any(|(table, ..)| table == CONTRACT_TABLE.name)
        {
            return Ok(None);
        }
        let schema = quote_identifier(SCHEMA);
        let contract = qualified(&CONTRACT_TABLE);
        let sql = sql!(
            "SELECT version FROM {catalog}.{schema}.{contract} WHERE contract = ?",
            catalog,
            schema,
            contract
        );
        let batches = self
            .connection
            .query_arrow(&sql, &[SqlValue::Text(CONTRACT.to_owned())])
            .map_err(|source| self.failed(source))?;
        Ok(batches
            .first()
            .and_then(|batch| batch.column(0).as_any().downcast_ref::<StringArray>())
            .filter(|column| !column.is_empty() && column.is_valid(0))
            .map(|column| column.value(0).to_owned()))
    }

    /// Every column of the schema `ops` of the database the connection opened, by table and
    /// position.
    fn columns(&mut self) -> Result<Vec<Present>, OpsError> {
        let batches = self
            .connection
            .query_arrow(
                &sql!(
                    "SELECT table_name, column_name, data_type, is_nullable \
                     FROM information_schema.columns \
                     WHERE table_catalog = current_database() AND table_schema = ? \
                     ORDER BY table_name, ordinal_position"
                ),
                &[SqlValue::Text(SCHEMA.to_owned())],
            )
            .map_err(|source| self.failed(source))?;
        let mut columns = Vec::new();
        for batch in &batches {
            let text = |index: usize| {
                batch
                    .columns()
                    .get(index)
                    .and_then(|column| column.as_any().downcast_ref::<StringArray>())
            };
            if let (Some(tables), Some(names), Some(kinds), Some(nulls)) =
                (text(0), text(1), text(2), text(3))
            {
                columns.extend((0..batch.num_rows()).map(|row| {
                    (
                        tables.value(row).to_owned(),
                        names.value(row).to_owned(),
                        kinds.value(row).to_owned(),
                        nulls.value(row) == "YES",
                    )
                }));
            }
        }
        Ok(columns)
    }

    /// The quoted name of the database the connection opened.
    fn catalog(&mut self) -> Result<SqlText, OpsError> {
        let batches = self
            .connection
            .query_arrow(&sql!("SELECT current_database()"), &[])
            .map_err(|source| self.failed(source))?;
        batches
            .first()
            .and_then(|batch| batch.column(0).as_any().downcast_ref::<StringArray>())
            .filter(|column| !column.is_empty() && column.is_valid(0))
            .map(|column| quote_identifier(column.value(0)))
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
