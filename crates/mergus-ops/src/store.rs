//! Operations, opened: its state version checked, its tables made when they are missing, and its
//! rows read with the types of the contract, in SQLite and in PostgreSQL alike (MG-REQ-0536,
//! MG-REQ-1541.4).

use arrow::array::{Array, RecordBatch, StringArray};
use mergus_contracts::names::STATE_VERSION;
use mergus_ports::{
    Clock, Database, DatabaseConnection, Extension, FileSystem, PortError, SqlText, SqlValue,
    message, quote_qualified, sql, verified_secret,
};
use mergus_security::ExposeSecret;

use crate::apart::Former;
use crate::error::OpsError;
use crate::settings::{OpsPlace, OpsSettings};
use crate::tables::{
    CONTRACT, CONTRACT_TABLE, CONTRACT_VERSION, STATE, TABLES, Table, create_statement,
    view_statement,
};
use crate::views::Views;
use crate::{apart, audit};

/// The name operations is attached by, and its schema in PostgreSQL (MG-REQ-0532.3).
pub(crate) const OPERATIONS: &str = "operations";

/// How many times a transaction that met another writer in PostgreSQL is tried (MG-REQ-0536.5):
/// each time it is, another one ended.
const TRIES: u32 = 200;

/// An open connection to operations. Only `mergus-ops` writes it (MG-REQ-0536).
pub struct OpsStore {
    name: String,
    /// The schema of its tables in the database attached as [`OPERATIONS`].
    schema: &'static str,
    connection: Box<dyn DatabaseConnection>,
    views: Views,
}

impl OpsStore {
    /// Opens operations at the place of `settings` through `database` to write it, making it when
    /// it is missing. One of another state version is kept apart and a new one begins, whose audit
    /// log starts with the hash of the last line of the former one (MG-REQ-0536.4).
    ///
    /// # Errors
    ///
    /// Fails with [`OpsError::File`] when its folder cannot be made or its file cannot be renamed,
    /// and with [`OpsError::Database`] when it cannot be opened or written.
    pub fn open(
        database: &dyn Database,
        files: &dyn FileSystem,
        settings: &OpsSettings,
        clock: &dyn Clock,
    ) -> Result<Self, OpsError> {
        if let Some(folder) = settings.place.file().and_then(std::path::Path::parent) {
            files
                .create_dir_all(folder)
                .map_err(|source| OpsError::File {
                    path: folder.display().to_string(),
                    source,
                })?;
        }
        let mut store = Self::attach(database, settings, false)?;
        let mut former = None;
        let mut state = store.state()?;
        if state.is_some_and(|found| found != STATE_VERSION) {
            drop(store);
            former = apart::set_apart((database, files, clock), settings)?;
            store = Self::attach(database, settings, false)?;
            state = store.state()?;
        }
        if state.is_none() {
            store.create(former.as_ref(), clock)?;
        }
        store.views.open();
        Ok(store)
    }

    /// Opens operations at the place of `settings` only to read it, writing nothing: `None` when
    /// there is none yet, or when it is of another state version, whose history this one does not
    /// read (MG-REQ-0536.4).
    ///
    /// # Errors
    ///
    /// Fails with [`OpsError::File`] when its file cannot be looked for, and with
    /// [`OpsError::Database`] when it cannot be opened or read.
    pub fn read(
        database: &dyn Database,
        files: &dyn FileSystem,
        settings: &OpsSettings,
    ) -> Result<Option<Self>, OpsError> {
        if let Some(file) = settings.place.file() {
            let exists = files.exists(file).map_err(|source| OpsError::File {
                path: file.display().to_string(),
                source,
            })?;
            if !exists {
                return Ok(None);
            }
        }
        let mut store = Self::attach(database, settings, true)?;
        if store.state()? != Some(STATE_VERSION) {
            return Ok(None);
        }
        store.views.open();
        Ok(Some(store))
    }

    /// Attaches operations to a session of its own.
    pub(crate) fn attach(
        database: &dyn Database,
        settings: &OpsSettings,
        read_only: bool,
    ) -> Result<Self, OpsError> {
        let name = settings.place.name();
        let schema = match &settings.place {
            OpsPlace::Sqlite(_) => "main",
            OpsPlace::Postgres { .. } | OpsPlace::Unknown { .. } => OPERATIONS,
        };
        let connected = database.connect_own().and_then(|mut connection| {
            attach(connection.as_mut(), &settings.place, read_only)?;
            Ok(connection)
        });
        match connected {
            Ok(connection) => Ok(Self {
                name,
                schema,
                connection,
                views: Views::default(),
            }),
            Err(source) => Err(OpsError::Database { name, source }),
        }
    }

    /// The state version of operations: `0` when its `contract` has rows and none of it, and `None`
    /// when that table is missing or empty (MG-REQ-1541.4).
    pub(crate) fn state(&mut self) -> Result<Option<u32>, OpsError> {
        let tables = sql!(
            "SELECT table_name FROM duckdb_tables() \
             WHERE database_name = ? AND schema_name = ? AND table_name = ?"
        );
        let named = [OPERATIONS, self.schema, CONTRACT_TABLE.name]
            .map(|name| SqlValue::Text(name.to_owned()));
        if self.texts(&tables, &named)?.is_empty() {
            return Ok(None);
        }
        let versions = sql!(
            "SELECT CASE WHEN contract = ? THEN version ELSE '0' END FROM {contract}",
            contract = self.table(&CONTRACT_TABLE)
        );
        let found = self.texts(&versions, &[SqlValue::Text(STATE.to_owned())])?;
        Ok(found
            .iter()
            .map(|version| version.parse().unwrap_or(0))
            .max())
    }

    /// Makes the tables and the rows of the contract, all or none; after `former`, the first line
    /// of the audit log names it.
    fn create(&mut self, former: Option<&Former>, clock: &dyn Clock) -> Result<(), OpsError> {
        if self.schema == OPERATIONS {
            let schema = sql!(
                "CALL postgres_execute('operations', 'CREATE SCHEMA IF NOT EXISTS operations')"
            );
            // Two commands that make it at once: the second one finds it made.
            if self.execute(&schema, &[]).is_err() {
                self.execute(&schema, &[])?;
            }
            self.execute(&sql!("CALL postgres_clear_cache()"), &[])?;
        }
        let rows = [
            (CONTRACT, CONTRACT_VERSION.to_owned()),
            (STATE, STATE_VERSION.to_string()),
        ];
        self.transaction(|store| {
            for table in &TABLES {
                let made = create_statement(table, &store.table(table));
                store.execute(&made, &[])?;
            }
            let contract = store.table(&CONTRACT_TABLE);
            for (name, version) in &rows {
                let row = [
                    SqlValue::Text((*name).to_owned()),
                    SqlValue::Text(version.clone()),
                    SqlValue::Text((*name).to_owned()),
                ];
                let insert = sql!(
                    "INSERT INTO {contract} SELECT ?, ? \
                     WHERE NOT EXISTS (SELECT 1 FROM {contract} WHERE contract = ?)",
                    contract
                );
                store.execute(&insert, &row)?;
            }
            match former {
                Some(former) => audit::begin_after(store, former, clock),
                None => Ok(()),
            }
        })
    }

    /// Makes each view that `sql` reads and the session lacks.
    fn typed(&mut self, sql: &SqlText) -> Result<(), PortError> {
        for table in self.views.lacking(sql.as_str()) {
            let view = view_statement(table, &self.table(table));
            self.connection.execute(&view, &[])?;
            self.views.add(table);
        }
        Ok(())
    }

    /// The qualified name of `table`, which only a statement that writes needs: a query reads the
    /// view of its name.
    #[must_use]
    pub fn table(&self, table: &Table) -> SqlText {
        quote_qualified(&[OPERATIONS, self.schema, table.name])
    }

    /// Whether operations is in PostgreSQL.
    pub(crate) fn in_postgres(&self) -> bool {
        self.schema == OPERATIONS
    }

    /// The name errors give it.
    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    /// Runs `work` in one transaction, rolled back when it fails. It waits for another writer, or is
    /// run again when it met one, from what that one wrote (MG-REQ-0536.5).
    ///
    /// # Errors
    ///
    /// Fails with the error of `work`, and with [`OpsError::Database`] when the transaction cannot
    /// be committed.
    pub fn transaction<R>(
        &mut self,
        mut work: impl FnMut(&mut Self) -> Result<R, OpsError>,
    ) -> Result<R, OpsError> {
        self.retried(|store| {
            store.begin()?;
            let made = work(store)?;
            store.commit()?;
            Ok(made)
        })
    }

    /// As [`OpsStore::transaction`], but leaves the transaction open for [`OpsStore::commit`].
    pub(crate) fn begun<R>(
        &mut self,
        mut work: impl FnMut(&mut Self) -> Result<R, OpsError>,
    ) -> Result<R, OpsError> {
        self.retried(|store| {
            store.begin()?;
            work(store)
        })
    }

    /// Begins a transaction. In SQLite it writes first, which waits for the writer before it: one
    /// that reads and then writes fails at once instead (MG-REQ-0536.5).
    fn begin(&mut self) -> Result<(), OpsError> {
        self.execute(&sql!("BEGIN TRANSACTION"), &[])?;
        if !self.in_postgres() {
            // Mergus reads this number nowhere, and it needs no table.
            let first = sql!("FROM sqlite_query('operations', 'PRAGMA user_version = 0')");
            self.query(&first, &[])?;
        }
        Ok(())
    }

    /// Commits the transaction [`OpsStore::begun`] left open.
    pub(crate) fn commit(&mut self) -> Result<(), OpsError> {
        self.execute(&sql!("COMMIT"), &[]).map(|_| ())
    }

    /// Runs `attempt`, which begins a transaction, until it does not meet another writer. One in
    /// SQLite has already waited for it.
    fn retried<R>(
        &mut self,
        mut attempt: impl FnMut(&mut Self) -> Result<R, OpsError>,
    ) -> Result<R, OpsError> {
        let mut tries = 1;
        loop {
            let error = match attempt(self) {
                Ok(made) => return Ok(made),
                Err(error) => error,
            };
            // A transaction that already ended has nothing to roll back.
            let _ = self.execute(&sql!("ROLLBACK"), &[]);
            self.views.forget();
            if !self.in_postgres() || !error.met_another_writer() || tries == TRIES {
                return Err(error);
            }
            tries += 1;
        }
    }

    /// Runs `sql` with `params`.
    ///
    /// # Errors
    ///
    /// Fails with [`OpsError::Database`] when the statement fails.
    pub fn execute(&mut self, sql: &SqlText, params: &[SqlValue]) -> Result<usize, OpsError> {
        let done = self
            .typed(sql)
            .and_then(|()| self.connection.execute(sql, params));
        done.map_err(|source| self.failed(source))
    }

    /// The rows of the query `sql` with `params`.
    ///
    /// # Errors
    ///
    /// Fails with [`OpsError::Database`] when the query fails.
    pub fn query(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
    ) -> Result<Vec<RecordBatch>, OpsError> {
        let rows = self
            .typed(sql)
            .and_then(|()| self.connection.query_arrow(sql, params));
        rows.map_err(|source| self.failed(source))
    }

    /// The texts of the first column of the rows of `sql` with `params`.
    pub(crate) fn texts(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
    ) -> Result<Vec<String>, OpsError> {
        let batches = self.query(sql, params)?;
        Ok(batches
            .iter()
            .filter_map(|batch| batch.columns().first()?.as_any().downcast_ref())
            .flat_map(|column: &StringArray| column.iter().flatten().map(str::to_owned))
            .collect())
    }

    /// The error of `source` on this database.
    fn failed(&self, source: PortError) -> OpsError {
        OpsError::Database {
            name: self.name.clone(),
            source,
        }
    }
}

/// Attaches the operations at `place` to `connection` as [`OPERATIONS`]. A failure that can hold
/// the connection of a PostgreSQL database does not keep its text.
fn attach(
    connection: &mut dyn DatabaseConnection,
    place: &OpsPlace,
    read_only: bool,
) -> Result<(), PortError> {
    let (extension, given) = match place {
        OpsPlace::Sqlite(file) => (Extension::Sqlite, file.display().to_string()),
        OpsPlace::Postgres { connection, .. } => (
            Extension::Postgres,
            verified_secret(connection.expose_secret())?,
        ),
        OpsPlace::Unknown { reason, .. } => {
            return Err(PortError::Failed(message!(
                "ops-place-unknown",
                reason = reason.to_string()
            )));
        }
    };
    connection.load_extension(extension)?;
    // A SQLite file is read while another command writes it, and a writer waits for the other
    // one (MG-REQ-0536.5).
    let sql = match (extension, read_only) {
        (Extension::Postgres, false) => {
            sql!("ATTACH ? AS operations (TYPE postgres, SCHEMA 'operations')")
        }
        (Extension::Postgres, true) => {
            sql!("ATTACH ? AS operations (TYPE postgres, SCHEMA 'operations', READ_ONLY)")
        }
        (_, false) => {
            sql!("ATTACH ? AS operations (TYPE sqlite, BUSY_TIMEOUT 60000, JOURNAL_MODE 'WAL')")
        }
        (_, true) => sql!("ATTACH ? AS operations (TYPE sqlite, BUSY_TIMEOUT 60000, READ_ONLY)"),
    };
    let attached = connection.execute(&sql, &[SqlValue::Text(given)]);
    match attached {
        Err(_) if extension == Extension::Postgres => {
            Err(PortError::Failed(message!("ops-not-attached")))
        }
        attached => attached.map(|_| ()),
    }
}
