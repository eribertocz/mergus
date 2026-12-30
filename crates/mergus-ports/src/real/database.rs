//! In-process DuckDB with the `ducklake`, `postgres` and `httpfs` extensions pinned and cached
//! (MG-REQ-0194), which attaches database sources read-only (MG-REQ-0196).

// size: where the cache and the relative paths of DuckDB start is decided with its other paths, and
// the limits of a connection with its other settings

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use arrow::record_batch::RecordBatch;
use duckdb::Connection;

use crate::quote::quote_identifier;
use crate::{
    CancelToken, Database, DatabaseConnection, DatabaseLocation, DuckLakeAccess, DuckLakeCatalog,
    Extension, LoadedExtension, MacroRun, Message, Operation, PortError, Resources, ResultColumn,
    SessionLimit, SessionLock, SqlText, SqlValue, message, sql,
};
use locked::checked;
use protection::not_loaded;

#[cfg(test)]
mod describe_tests;
mod files;
#[cfg(test)]
mod interrupt_tests;
mod kept;
#[cfg(test)]
mod kept_tests;
mod locked;
mod missing;
mod protection;
mod resources;
mod sandbox;
#[cfg(test)]
mod sandbox_tests;
mod store;
#[cfg(test)]
mod store_tests;
#[cfg(test)]
mod tests;
mod zones;

/// The host DuckDB downloads its extensions from (MG-REQ-0194.1).
const HOST: &str = "extensions.duckdb.org";

/// Whether an extension is installed, whether the instance has it loaded, and its version.
const STATUS: SqlText = sql!(
    "SELECT installed, loaded, coalesce(extension_version, '') FROM duckdb_extensions() \
     WHERE extension_name = ? OR list_contains(aliases, ?)"
);

/// How often a running statement looks at its cancel token.
const POLL: Duration = Duration::from_millis(10);

/// DuckDB, unable to install or load any extension on its own and refusing unsigned ones. It
/// installs only the extensions of [`Extension`], from `extensions.duckdb.org` at the version
/// of the bundled DuckDB, into `mergus/duckdb/extensions/` under the user cache directory,
/// or under the directory given to [`RealDatabase::caching_in`],
/// the first time one is needed; later uses load it from there.
#[derive(Clone, Debug)]
pub struct RealDatabase {
    extension_dir: PathBuf,
    /// The repository extensions are installed from; DuckDB's own when `None`.
    repository: Option<String>,
    /// DuckDB's temporary directory; DuckDB's default when `None` (MG-REQ-1053.2).
    temp_directory: Option<PathBuf>,
    /// The memory and threads of each connection; DuckDB's defaults when `None`
    /// (MG-REQ-0716).
    limit: Option<SessionLimit>,
    /// The extensions that could not be downloaded a moment ago.
    missing: missing::Missing,
    /// How many times an instance loaded an extension.
    loads: Arc<AtomicUsize>,
    /// The instances for the sessions of [`Database::connect_own`].
    kept: kept::Kept,
}

impl RealDatabase {
    /// Returns a database that caches its extensions under `user_cache_dir`, the
    /// user cache directory given by [`crate::Environment::cache_dir`].
    #[must_use]
    pub fn new(user_cache_dir: &Path) -> Self {
        Self::caching_in(&user_cache_dir.join("mergus"))
    }

    /// Makes every relative path of a statement start at `root`, whichever directory the
    /// process was started in. DuckDB resolves it from the current directory of the process,
    /// which this sets; call it once, before any other path is read.
    ///
    /// # Errors
    ///
    /// Fails when `root` is not a directory that can be entered.
    pub fn resolve_from(root: &Path) -> Result<(), PortError> {
        std::env::set_current_dir(root)
            .map_err(|error| files::place(Operation::Enter, root).io(&error))
    }

    /// Returns a database that caches its extensions under `cache`, the directory `[cache]`
    /// of the project sets, which replaces `mergus/` under the user cache directory
    /// (MG-REQ-1550.2).
    #[must_use]
    pub fn caching_in(cache: &Path) -> Self {
        Self {
            extension_dir: cache.join("duckdb").join("extensions"),
            repository: None,
            temp_directory: None,
            limit: None,
            missing: missing::Missing::default(),
            loads: Arc::default(),
            kept: kept::Kept::default(),
        }
    }

    /// Returns the directory the extensions are cached in.
    #[must_use]
    pub fn extension_dir(&self) -> &Path {
        &self.extension_dir
    }

    /// How many times its connections, and those of the databases made from it, loaded an
    /// extension that their instance did not have. Each one reads the whole file of the extension
    /// to check its signature, which is most of what a short command does.
    #[must_use]
    pub fn loads(&self) -> usize {
        self.loads.load(Ordering::Relaxed)
    }

    /// Returns the host extensions are downloaded from.
    #[must_use]
    pub fn host(&self) -> &str {
        self.repository.as_deref().map_or(HOST, |repository| {
            let rest = repository
                .split_once("://")
                .map_or(repository, |(_, rest)| rest);
            rest.split('/').next().unwrap_or(rest)
        })
    }

    /// The session of `connection`, whose instance is of `lease` when another one can use it next.
    fn session(
        &self,
        connection: Connection,
        lease: Option<Arc<kept::Lease>>,
    ) -> Box<dyn DatabaseConnection> {
        Box::new(RealConnection {
            connection,
            extension_dir: self.extension_dir.clone(),
            host: self.host().to_owned(),
            missing: self.missing.clone(),
            loads: Arc::clone(&self.loads),
            loaded: Vec::new(),
            cancel: None,
            spill: self.temp_directory.clone(),
            locked: false,
            lease,
        })
    }
}

impl Database for RealDatabase {
    fn connect(
        &self,
        location: &DatabaseLocation,
    ) -> Result<Box<dyn DatabaseConnection>, PortError> {
        let config = self.config()?;
        let connection = match location {
            DatabaseLocation::InMemory => {
                Connection::open_in_memory_with_flags(config).map_err(failed)
            }
            DatabaseLocation::File(path) => files::read_write(config, path),
            DatabaseLocation::ReadOnly(path) => files::read_only(config, path),
        }?;
        zones::in_utc(&connection)?;
        Ok(self.session(connection, None))
    }

    /// Its instance may have served another session: only the extensions that one loaded are left.
    fn connect_own(&self) -> Result<Box<dyn DatabaseConnection>, PortError> {
        let (connection, lease) = self.leased()?;
        Ok(self.session(connection, Some(Arc::new(lease))))
    }

    /// Opens an in-memory connection limited to `location`, its configuration locked.
    fn connect_files(&self, location: &Path) -> Result<Box<dyn DatabaseConnection>, PortError> {
        let connection = files::limited(self.config()?, location)?;
        Ok(self.session(connection, None))
    }

    /// Returns a copy of this database whose connections spill to `dir`.
    fn spilling_to(&self, dir: &Path) -> Option<Box<dyn Database>> {
        Some(Box::new(self.spilling_into(dir)))
    }

    fn resources(&self) -> Result<Option<Resources>, PortError> {
        self.found().map(Some)
    }

    fn limited_to(&self, limit: SessionLimit) -> Option<Box<dyn Database>> {
        Some(Box::new(Self {
            limit: Some(limit),
            ..self.clone()
        }))
    }

    fn session_limit(&self) -> Option<SessionLimit> {
        self.limit
    }

    /// Opens the session with the configuration of every connection, then turns external
    /// access off and locks the configuration.
    fn run_macros(&self, script: &SqlText) -> Result<MacroRun, PortError> {
        sandbox::run(self.config()?, script)
    }
}

/// A connection of [`RealDatabase`].
struct RealConnection {
    connection: Connection,
    extension_dir: PathBuf,
    host: String,
    /// The extensions that could not be downloaded a moment ago.
    missing: missing::Missing,
    /// The loads of every connection of its database.
    loads: Arc<AtomicUsize>,
    /// The load registry: every extension loaded, with the version DuckDB reports.
    loaded: Vec<LoadedExtension>,
    /// The token every statement watches, once [`DatabaseConnection::interrupt_on`] set it.
    cancel: Option<CancelToken>,
    /// The database's spill directory, inside which a locked session spills (MG-REQ-0134.3).
    spill: Option<PathBuf>,
    /// Whether [`DatabaseConnection::lock`] locked the session.
    locked: bool,
    /// Its use of an instance that others use after it. The last field, so that it is dropped once
    /// `connection` is closed.
    lease: Option<Arc<kept::Lease>>,
}

impl RealConnection {
    /// Tells the lease of the instance, if it has one, what is about to run.
    fn runs(&self, sql: &SqlText) {
        if let Some(lease) = &self.lease {
            lease.runs(sql);
        }
    }

    /// Returns whether `extension` is installed, whether the instance has it loaded, and the
    /// version DuckDB reports for it.
    fn status(&self, extension: Extension) -> Result<(bool, bool, String), PortError> {
        let name = extension.name();
        self.connection
            .query_row(STATUS.as_str(), [name, name], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .map_err(failed)
    }
}

impl DatabaseConnection for RealConnection {
    fn interrupt_on(&mut self, cancel: &CancelToken) {
        self.cancel = Some(cancel.clone());
    }

    fn lock(&mut self, lock: &SessionLock) -> Result<(), PortError> {
        locked::lock(&self.connection, self.spill.as_deref(), lock).map(|()| self.locked = true)
    }

    fn execute(&mut self, sql: &SqlText, params: &[SqlValue]) -> Result<usize, PortError> {
        self.runs(sql);
        let (connection, failed) = (&self.connection, checked(self.locked, failed));
        watched(connection, self.cancel.as_ref(), || {
            connection
                .execute(
                    sql.as_str(),
                    duckdb::params_from_iter(params.iter().map(value)),
                )
                .map_err(failed)
        })
    }

    fn query_arrow(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
    ) -> Result<Vec<RecordBatch>, PortError> {
        self.runs(sql);
        let (connection, failed) = (&self.connection, checked(self.locked, failed));
        watched(connection, self.cancel.as_ref(), || {
            let mut statement = connection.prepare(sql.as_str()).map_err(&failed)?;
            let batches = statement
                .query_arrow(duckdb::params_from_iter(params.iter().map(value)))
                .map_err(failed)?
                .collect();
            Ok(batches)
        })
    }

    /// Runs the statement with DuckDB's streaming execution (`stream_arrow`), so that DuckDB
    /// produces each batch only when the one before it has been handled, and a fetch error is
    /// returned, never a panic.
    fn query_arrow_each(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
        each: &mut dyn FnMut(RecordBatch) -> Result<(), PortError>,
    ) -> Result<(), PortError> {
        self.runs(sql);
        let (connection, failed) = (&self.connection, checked(self.locked, failed));
        watched(connection, self.cancel.as_ref(), || {
            let mut statement = connection.prepare(sql.as_str()).map_err(&failed)?;
            let batches = statement
                .stream_arrow(duckdb::params_from_iter(params.iter().map(value)))
                .map_err(&failed)?;
            for batch in batches {
                each(batch.map_err(&failed)?)?;
            }
            Ok(())
        })
    }

    fn connect_again(&mut self) -> Result<Box<dyn DatabaseConnection>, PortError> {
        Ok(Box::new(Self {
            connection: self.connection.try_clone().map_err(failed)?,
            extension_dir: self.extension_dir.clone(),
            host: self.host.clone(),
            missing: self.missing.clone(),
            loads: Arc::clone(&self.loads),
            loaded: self.loaded.clone(),
            cancel: self.cancel.clone(),
            spill: self.spill.clone(),
            locked: self.locked,
            lease: self.lease.clone(),
        }))
    }

    /// Binds `sql` with `params` under `DESCRIBE`, which gives the names and types of its
    /// result and runs none of it.
    fn describe(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
    ) -> Result<Vec<ResultColumn>, PortError> {
        let describe = sql!("DESCRIBE {sql}", sql);
        let refused = checked(self.locked, unprepared);
        let mut statement = self
            .connection
            .prepare(describe.as_str())
            .map_err(&refused)?;
        statement
            .query_map(duckdb::params_from_iter(params.iter().map(value)), |row| {
                Ok(ResultColumn {
                    name: row.get(0)?,
                    data_type: row.get(1)?,
                })
            })
            .and_then(Iterator::collect)
            .map_err(refused)
    }

    fn append_arrow(&mut self, table: &str, batch: &RecordBatch) -> Result<(), PortError> {
        if let Some(naive) =
            zones::exact(batch).map_err(|error| PortError::Failed(Message::said(error)))?
        {
            return zones::append(&self.connection, table, naive).map_err(failed);
        }
        let mut appender = self.connection.appender(table).map_err(failed)?;
        appender
            .append_record_batch(batch.clone())
            .and_then(|()| appender.flush())
            .map_err(failed)
    }

    fn load_extension(&mut self, extension: Extension) -> Result<(), PortError> {
        let name = extension.name();
        let quoted = quote_identifier(name);
        let (installed, was_loaded, _) = self.status(extension)?;
        if !installed {
            // Made here, so that a cache that cannot be written keeps its kind.
            std::fs::create_dir_all(&self.extension_dir)
                .map_err(|error| files::place(Operation::Create, &self.extension_dir).io(&error))?;
            let install = sql!("INSTALL {quoted}", quoted);
            // Another command that installs it at once may leave it there, which fails this one.
            let download = || {
                self.connection.execute_batch(install.as_str()).is_ok()
                    || self
                        .status(extension)
                        .is_ok_and(|(installed, ..)| installed)
            };
            if !self.missing.get(extension, download) {
                return Err(PortError::ExtensionUnavailable {
                    extension: name.to_owned(),
                    host: self.host.clone(),
                    cache_dir: self.extension_dir.clone(),
                });
            }
        }
        self.connection
            .execute_batch(sql!("LOAD {quoted}", quoted).as_str())
            .map_err(|error| not_loaded(extension, &self.extension_dir, error))?;
        if !was_loaded {
            self.loads.fetch_add(1, Ordering::Relaxed);
        }
        let (.., version) = self.status(extension)?;
        self.loaded.retain(|loaded| loaded.extension != extension);
        self.loaded.push(LoadedExtension { extension, version });
        Ok(())
    }

    fn loaded_extensions(&self) -> Vec<LoadedExtension> {
        self.loaded.clone()
    }

    fn attach_ducklake(
        &mut self,
        catalog: &DuckLakeCatalog,
        access: &DuckLakeAccess,
    ) -> Result<(), PortError> {
        self.attach_store(catalog, access)
    }
}

/// Runs `statement` on `connection`. With a `cancel` token, it fails with
/// [`PortError::Cancelled`] without running when the token is set, and otherwise runs while
/// a watcher interrupts `connection` every [`POLL`] once the token is set: DuckDB discards an
/// interrupt that comes before the query starts executing, so it is repeated until the
/// statement returns. A statement that fails once the token is set was interrupted.
fn watched<T>(
    connection: &Connection,
    cancel: Option<&CancelToken>,
    statement: impl FnOnce() -> Result<T, PortError>,
) -> Result<T, PortError> {
    let Some(cancel) = cancel else {
        return statement();
    };
    if cancel.is_cancelled() {
        return Err(PortError::Cancelled);
    }
    let handle = connection.interrupt_handle();
    let (done, finished) = mpsc::channel::<()>();
    let result = thread::scope(|scope| {
        scope.spawn(move || {
            while let Err(RecvTimeoutError::Timeout) = finished.recv_timeout(POLL) {
                if cancel.is_cancelled() {
                    handle.interrupt();
                }
            }
        });
        let result = statement();
        // Dropping the sender ends the watcher at once, before the scope joins it.
        drop(done);
        result
    });
    match result {
        Err(_) if cancel.is_cancelled() => Err(PortError::Cancelled),
        result => result,
    }
}

/// Converts a bound value into DuckDB's.
fn value(value: &SqlValue) -> duckdb::types::Value {
    match value {
        SqlValue::Null => duckdb::types::Value::Null,
        SqlValue::Boolean(value) => duckdb::types::Value::Boolean(*value),
        SqlValue::Integer(value) => duckdb::types::Value::BigInt(*value),
        SqlValue::Double(value) => duckdb::types::Value::Double(*value),
        SqlValue::Text(value) => duckdb::types::Value::Text(value.clone()),
        SqlValue::Date(days) => duckdb::types::Value::Date32(*days),
        // The SQL reads a `TIMESTAMPTZ` with `CAST(<parameter> AS TIMESTAMPTZ)`, in UTC, the
        // zone of every session (MG-REQ-0605).
        SqlValue::Timestamp(micros) | SqlValue::TimestampTz(micros) => {
            duckdb::types::Value::Timestamp(duckdb::types::TimeUnit::Microsecond, *micros)
        }
        SqlValue::List(items) => {
            duckdb::types::Value::List(items.iter().map(self::value).collect())
        }
    }
}

/// The kinds of DuckDB error, as DuckDB starts their message, that the text of a query causes
/// while DuckDB only prepares it, with no row to read: its syntax and its names, a constant that
/// does not convert, a function of an extension Mergus does not have, or what DuckDB does not
/// implement (MG-REQ-0605).
const UNPREPARED: [&str; 11] = [
    "Parser Error: ",
    "Catalog Error: ",
    "Binder Error: ",
    "Conversion Error: ",
    "Invalid Error: ",
    "Invalid Input Error: ",
    "Invalid type Error: ",
    "Missing Extension Error: ",
    "Not implemented Error: ",
    "Out of Range Error: ",
    "Syntax Error: ",
];

/// Converts a DuckDB error of a query DuckDB only prepares into [`PortError::Refused`] when
/// its text caused it, keeping DuckDB's message without the statement it quotes, else into
/// [`PortError::Failed`].
fn unprepared(error: duckdb::Error) -> PortError {
    let text = error.to_string();
    if UNPREPARED.iter().any(|kind| text.starts_with(kind)) {
        let message = text.split("\n\nLINE ").next().unwrap_or(&text);
        PortError::Refused(message.trim_end().to_owned())
    } else {
        failed(error)
    }
}

/// Converts a DuckDB error into a [`PortError`].
fn failed(error: duckdb::Error) -> PortError {
    told(&error.to_string())
}

/// The failure that DuckDB tells with `detail`, without the connection it may hold.
fn told(detail: &str) -> PortError {
    let detail = store::without_connection(detail);
    if store::MET.iter().any(|words| detail.contains(words)) {
        return PortError::Contended { detail };
    }
    PortError::Failed(message!("ports-duckdb-cannot-run", error = detail))
}
