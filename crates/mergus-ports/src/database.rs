// size: one port: every operation of a connection and of the DuckDB that opens it, with its rule
//! The `Database` port: in-process DuckDB connections that run SQL, read and write Arrow,
//! attach DuckLake catalogs (MG-REQ-0194) and attach database sources read-only
//! (MG-REQ-0196).

use std::path::{Path, PathBuf};

use arrow::record_batch::RecordBatch;

use crate::column::{ResultColumn, is_column_type};
use crate::ducklake::{DuckLakeAccess, DuckLakeCatalog};
use crate::macros::MacroRun;
use crate::quote::quote_identifier;
use crate::session::{PostgresSource, drop_secret, protected_connection, secret_name};
use crate::tls::verified_connection;
use crate::{
    CancelToken, Extension, LoadedExtension, PortError, Resources, SessionLimit, SessionLock,
};

/// A value bound to a parameter of a SQL statement. Values are always bound, never
/// concatenated into the SQL text (MG-REQ-0007).
#[derive(Clone, Debug, PartialEq)]
pub enum SqlValue {
    /// SQL `NULL`.
    Null,
    /// A `BOOLEAN`.
    Boolean(bool),
    /// A `BIGINT`.
    Integer(i64),
    /// A `DOUBLE`.
    Double(f64),
    /// A `VARCHAR`.
    Text(String),
    /// A `DATE`: days since 1970-01-01.
    Date(i32),
    /// A `TIMESTAMP`: microseconds since 1970-01-01 00:00:00, without a time zone.
    Timestamp(i64),
    /// A `TIMESTAMPTZ`: microseconds since 1970-01-01 00:00:00 UTC. The `duckdb` crate binds
    /// no `TIMESTAMPTZ`, so it is bound as the `TIMESTAMP` of that UTC instant, which the SQL
    /// reads with `CAST(<parameter> AS TIMESTAMPTZ)`. Without the `icu` extension, which
    /// MG-REQ-0194 does not load, DuckDB casts it as UTC: the instant is kept.
    TimestampTz(i64),
    /// A list of values of one type. One of `TIMESTAMPTZ` is bound as one of `TIMESTAMP`,
    /// which the SQL reads with `CAST(<parameter> AS TIMESTAMPTZ[])`.
    List(Vec<SqlValue>),
}

/// Where a connection keeps its database.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DatabaseLocation {
    /// A database in memory, gone when the connection closes.
    InMemory,
    /// The DuckDB file at this path, created when it does not exist.
    File(PathBuf),
    /// The DuckDB file at this path, opened read-only and never created. Opening it fails
    /// with [`PortError::NotFound`] when it does not exist, and with [`PortError::Conflict`]
    /// when another process holds it.
    ReadOnly(PathBuf),
}

/// In-process DuckDB.
pub trait Database: Send + Sync {
    /// Opens a connection to the database at `location`.
    ///
    /// # Errors
    ///
    /// Fails with a [`PortError`] of its kind when the database cannot be opened.
    fn connect(
        &self,
        location: &DatabaseLocation,
    ) -> Result<Box<dyn DatabaseConnection>, PortError>;

    /// Opens an in-memory connection that reads files only under `location`, its
    /// configuration locked (MG-REQ-0454). The default fails.
    ///
    /// # Errors
    ///
    /// Fails with a [`PortError`] of its kind when the connection cannot be opened or limited.
    fn connect_files(&self, location: &Path) -> Result<Box<dyn DatabaseConnection>, PortError> {
        let shown = location.display();
        Err(PortError::Failed(format!(
            "cannot limit a connection to `{shown}`"
        )))
    }

    /// Returns this database with DuckDB's temporary directory, where it spills what does not
    /// fit in memory, set to `dir` for every connection it opens (MG-REQ-1053.2). The default
    /// returns `None`: a database that never spills to disk.
    fn spilling_to(&self, dir: &Path) -> Option<Box<dyn Database>> {
        let _ = dir;
        None
    }

    /// The memory and the processors its sessions can use: those of the machine, or of the
    /// container the process runs in when it has less (MG-REQ-0716). The default returns
    /// `None`: a database whose sessions have no limit to share.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::Failed`] when they cannot be found.
    fn resources(&self) -> Result<Option<Resources>, PortError> {
        Ok(None)
    }

    /// Returns this database with every connection it opens limited to `limit`
    /// (MG-REQ-0716). The default returns `None`: a database without
    /// [`Database::resources`].
    fn limited_to(&self, limit: SessionLimit) -> Option<Box<dyn Database>> {
        let _ = limit;
        None
    }

    /// The limit of every connection it opens, when [`Database::limited_to`] set one.
    fn session_limit(&self) -> Option<SessionLimit> {
        None
    }

    /// Runs `script`, the text of one macro file, in a fresh in-memory session opened with
    /// external access off and the configuration locked, so that no file, network, `ATTACH`,
    /// `INSTALL`, `LOAD` or `SET` can succeed (MG-REQ-0641.1); and returns what the session
    /// shows before and after it ran (MG-REQ-0641.2, MG-REQ-0641.3, MG-REQ-0642.2). A refused
    /// statement is part of the answer, not a failure.
    ///
    /// The default fails: only a database that can open such a session implements it.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::Failed`] when the session cannot be opened or its catalog
    /// cannot be read.
    fn run_macros(&self, script: &str) -> Result<MacroRun, PortError> {
        let _ = script;
        Err(PortError::Failed(
            "this database cannot run macro files".to_owned(),
        ))
    }
}

/// An open DuckDB connection.
pub trait DatabaseConnection: Send {
    /// Makes every later statement watch `cancel`: one that starts or runs once it is set is
    /// interrupted, even before its first batch, and fails with [`PortError::Cancelled`]
    /// (MG-REQ-0708.1). The default does nothing: the caller checks between batches.
    fn interrupt_on(&mut self, _cancel: &CancelToken) {}

    /// Locks the session before it runs the first project text (MG-REQ-0134): gives it a
    /// temporary directory of its own inside the database's spill directory, when the
    /// database has one; allows what `lock` names; then sets `enable_external_access = false`
    /// and `lock_configuration = true`. Every later statement the session refuses for the
    /// lock fails with [`PortError::LockRefused`].
    ///
    /// The default does nothing: a connection that wraps another MUST forward this method.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::Failed`] when a setting cannot be set.
    fn lock(&mut self, lock: &SessionLock) -> Result<(), PortError> {
        let _ = lock;
        Ok(())
    }

    /// Runs the statement `sql` with `params` bound to its parameters, and returns the number
    /// of rows it changed.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::Failed`] when the statement fails.
    fn execute(&mut self, sql: &str, params: &[SqlValue]) -> Result<usize, PortError>;

    /// Runs the query `sql` with `params` bound to its parameters, and returns its rows as
    /// Arrow record batches.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::Failed`] when the query fails.
    fn query_arrow(
        &mut self,
        sql: &str,
        params: &[SqlValue],
    ) -> Result<Vec<RecordBatch>, PortError>;

    /// Runs the query `sql` with `params` bound to its parameters, and calls `each` with each
    /// Arrow record batch of its rows, in order, as the database produces them, so that the
    /// caller never holds more than one batch. It stops at the first error of `each`.
    ///
    /// The default collects the rows with [`DatabaseConnection::query_arrow`] first; the real
    /// and simulated databases stream them. A connection that wraps another must forward this
    /// method, or it collects.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::Failed`] when the query fails, and with the error of `each`
    /// when it fails.
    fn query_arrow_each(
        &mut self,
        sql: &str,
        params: &[SqlValue],
        each: &mut dyn FnMut(RecordBatch) -> Result<(), PortError>,
    ) -> Result<(), PortError> {
        for batch in self.query_arrow(sql, params)? {
            each(batch)?;
        }
        Ok(())
    }

    /// Opens another connection to the database of this one: it sees the same tables and
    /// attached catalogs, runs its statements in transactions of its own, and watches the same
    /// cancel token. A read that streams takes one, so that this connection stays free.
    ///
    /// A connection that wraps another MUST forward this method and wrap what it returns: the
    /// default fails.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::Failed`] when the connection cannot be opened.
    fn connect_again(&mut self) -> Result<Box<dyn DatabaseConnection>, PortError> {
        Err(PortError::Failed(
            "this connection cannot open another to its database".to_owned(),
        ))
    }

    /// Returns the columns of the result of the query `sql` with `params` bound to its
    /// parameters, as DuckDB binds it, without running it, so no data is read
    /// (MG-REQ-0604).
    ///
    /// A connection that wraps another MUST forward this method: the default fails.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::Refused`] when DuckDB refuses the query (a parser, catalog or
    /// binder error), and with [`PortError::Failed`] when DuckDB fails otherwise or the
    /// connection cannot describe queries.
    fn describe(&mut self, sql: &str, params: &[SqlValue]) -> Result<Vec<ResultColumn>, PortError> {
        let _ = params;
        Err(PortError::Failed(format!(
            "this connection cannot describe `{sql}`"
        )))
    }

    /// Creates the empty table `table`, in the schema `schema` (created when missing) or in
    /// the main schema, with `columns`: their names quoted, their DuckDB types as written
    /// when each is a scalar type of [`is_column_type`].
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::UnsupportedType`] for a type that is not, before any
    /// statement, and with [`PortError::Failed`] when a statement fails.
    fn create_empty_table(
        &mut self,
        schema: Option<&str>,
        table: &str,
        columns: &[ResultColumn],
    ) -> Result<(), PortError> {
        if let Some(column) = columns
            .iter()
            .find(|column| !is_column_type(&column.data_type))
        {
            return Err(PortError::UnsupportedType(column.data_type.clone()));
        }
        let mut name = quote_identifier(table);
        if let Some(schema) = schema {
            let schema = quote_identifier(schema);
            // sql: identifiers quoted by quote_identifier
            self.execute(&format!("CREATE SCHEMA IF NOT EXISTS {schema}"), &[])?;
            name = format!("{schema}.{name}");
        }
        // Every type is one of `is_column_type`, never other text.
        let columns: Vec<String> = columns
            .iter()
            .map(|column| format!("{} {}", quote_identifier(&column.name), column.data_type))
            .collect();
        let columns = columns.join(", ");
        // sql: identifiers quoted by quote_identifier
        self.execute(&format!("CREATE TABLE {name} ({columns})"), &[])
            .map(|_| ())
    }

    /// Appends the rows of `batch` to the existing table `table` of the main schema.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::Failed`] when the table does not exist or does not match the
    /// batch.
    fn append_arrow(&mut self, table: &str, batch: &RecordBatch) -> Result<(), PortError>;

    /// Attaches the DuckLake catalog `catalog`, loading the `ducklake` extension first.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::UnverifiedTls`] for a PostgreSQL catalog whose connection is
    /// not local and sets an `sslmode` other than `verify-full` (MG-REQ-1052), before any
    /// statement; with [`PortError::ExtensionUnavailable`] when the extension is not cached
    /// and cannot be downloaded; and with [`PortError::Failed`] when the catalog cannot be
    /// attached.
    fn attach_ducklake(&mut self, catalog: &DuckLakeCatalog) -> Result<(), PortError>;

    /// Attaches the DuckLake catalog `catalog` with the `ENCRYPTED` option, so that DuckLake
    /// encrypts every data and delete file it writes with a key of its own, kept in the
    /// catalog (MG-REQ-0515.1). It loads `httpfs`, whose crypto module DuckDB needs to write
    /// encrypted files, and `ducklake` first. A new catalog is created encrypted. `access`
    /// attaches it `READ_ONLY`, at a `SNAPSHOT_VERSION`, or both.
    ///
    /// The default fails: a connection that does not implement it never writes encrypted.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::UnencryptedCatalog`] when `catalog` exists and is not
    /// encrypted (MG-REQ-0515.3), with [`PortError::ExtensionUnavailable`] when an extension
    /// is not cached and cannot be downloaded, and with [`PortError::Failed`] when the
    /// catalog cannot be attached.
    fn attach_ducklake_encrypted(
        &mut self,
        catalog: &DuckLakeCatalog,
        _access: &DuckLakeAccess,
    ) -> Result<(), PortError> {
        Err(PortError::Failed(format!(
            "this connection cannot attach the DuckLake catalog `{}` encrypted",
            catalog.metadata
        )))
    }

    /// Loads `extension`, installing it first when it is not cached, and records the version
    /// DuckDB reports for it in [`DatabaseConnection::loaded_extensions`].
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::ExtensionUnavailable`] when the extension is not cached and
    /// cannot be downloaded, with [`PortError::ExtensionRejected`] when DuckDB rejects its
    /// signature (MG-REQ-1058.1), and with [`PortError::Failed`] when it cannot be loaded.
    fn load_extension(&mut self, extension: Extension) -> Result<(), PortError>;

    /// Returns the extensions this connection loaded, with their versions, in load order.
    fn loaded_extensions(&self) -> Vec<LoadedExtension>;

    /// Attaches the DuckDB file at `location` read-only, with no extension, as
    /// `ATTACH '<location>' (READ_ONLY)` (MG-REQ-0196.1). DuckDB names it after the file
    /// name without its extension.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::Failed`] when the path is not valid Unicode or the file cannot
    /// be attached.
    fn attach_duckdb_file(&mut self, location: &Path) -> Result<(), PortError> {
        let location = location.to_str().ok_or_else(|| {
            PortError::Failed(format!(
                "the DuckDB file `{}` is not valid Unicode",
                location.display()
            ))
        })?;
        let params = [SqlValue::Text(location.to_owned())];
        self.execute("ATTACH ? (READ_ONLY)", &params).map(|_| ())
    }

    /// Attaches the PostgreSQL source `source` read-only with the `postgres` extension
    /// (MG-REQ-0196.2): sets the pool to `max_connections` connections, acquired in `wait`
    /// mode, and the statement timeout to `query_timeout` (MG-REQ-0196.3); puts the
    /// connection value, with the session parameters of MG-REQ-0429.2 and, when it sets no
    /// `sslmode`, `sslmode=verify-full` (MG-REQ-1052.2) added, into a
    /// temporary secret; then attaches with
    /// `ATTACH '' AS <alias> (TYPE postgres, SECRET <secret>, READ_ONLY)`. The secret is
    /// dropped when the attach fails.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::UnverifiedTls`] when the connection is not local and sets an
    /// `sslmode` other than `verify-full`, which it gets when it sets none (MG-REQ-1052);
    /// with [`PortError::SessionParameterSet`] when the connection value already sets
    /// `application_name` or `options` (MG-REQ-0429.3); both before any statement; with
    /// [`PortError::ExtensionUnavailable`] when the extension is not cached and cannot be
    /// downloaded; and with [`PortError::Failed`] when a statement fails.
    fn attach_postgres(&mut self, source: &PostgresSource) -> Result<(), PortError> {
        let connection =
            verified_connection(&protected_connection(&source.alias, &source.connection)?)?;
        self.load_extension(Extension::Postgres)?;
        let timeout = i64::try_from(source.query_timeout.as_millis()).unwrap_or(i64::MAX);
        let settings = [
            (
                "SET pg_pool_max_connections = ?",
                SqlValue::Integer(i64::from(source.max_connections)),
            ),
            (
                "SET pg_pool_acquire_mode = ?",
                SqlValue::Text("wait".to_owned()),
            ),
            (
                "SET pg_statement_timeout_millis = ?",
                SqlValue::Integer(timeout),
            ),
        ];
        for (sql, value) in settings {
            self.execute(sql, &[value])?;
        }
        let alias = quote_identifier(&source.alias);
        let secret = quote_identifier(&secret_name(&source.alias));
        // sql: identifiers quoted by quote_identifier
        let create = format!("CREATE TEMPORARY SECRET {secret} (TYPE postgres, URI ?)");
        self.execute(&create, &[SqlValue::Text(connection)])?;
        // sql: identifiers quoted by quote_identifier
        let attach = format!("ATTACH '' AS {alias} (TYPE postgres, SECRET {secret}, READ_ONLY)");
        if let Err(error) = self.execute(&attach, &[]) {
            // The attach error is the one reported; the secret is dropped on a best effort.
            self.execute(&drop_secret(&source.alias), &[]).ok();
            return Err(error);
        }
        Ok(())
    }

    /// Detaches the source attached as `alias` and drops its secret, if it has one
    /// (MG-REQ-0196.2).
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::Failed`] when nothing is attached as `alias` or the secret
    /// cannot be dropped.
    fn detach(&mut self, alias: &str) -> Result<(), PortError> {
        let quoted = quote_identifier(alias);
        self.execute(&format!("DETACH {quoted}"), &[])?;
        self.execute(&drop_secret(alias), &[]).map(|_| ())
    }
}
