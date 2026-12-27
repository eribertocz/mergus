//! In-process DuckDB with the `ducklake`, `postgres` and `httpfs` extensions pinned and cached
//! (MG-REQ-0194), which attaches database sources read-only (MG-REQ-0196).

// size: where the cache and the relative paths of DuckDB start is decided with its other paths, and
// the limits of a connection with its other settings

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use arrow::record_batch::RecordBatch;
use duckdb::Connection;

use super::RealFileSystem;
use crate::quote::quote_identifier;
use crate::{
    CancelToken, Database, DatabaseConnection, DatabaseLocation, DuckLakeAccess, DuckLakeCatalog,
    Extension, LoadedExtension, MacroRun, Message, Operation, PortError, Resources, ResultColumn,
    SessionLimit, SessionLock, SqlText, SqlValue, message, name_new_place, placed_elsewhere, sql,
    verified_catalog,
};
use locked::checked;
use protection::not_loaded;

#[cfg(test)]
mod describe_tests;
mod files;
#[cfg(test)]
mod interrupt_tests;
mod locked;
mod protection;
mod resources;
mod sandbox;
#[cfg(test)]
mod sandbox_tests;
#[cfg(test)]
mod tests;
mod zones;

/// The host DuckDB downloads its extensions from (MG-REQ-0194.1).
const HOST: &str = "extensions.duckdb.org";

/// Whether an extension is installed, and its version.
const STATUS: SqlText = sql!(
    "SELECT installed, coalesce(extension_version, '') FROM duckdb_extensions() \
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
        }
    }

    /// Returns the directory the extensions are cached in.
    #[must_use]
    pub fn extension_dir(&self) -> &Path {
        &self.extension_dir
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
        Ok(Box::new(RealConnection {
            connection,
            extension_dir: self.extension_dir.clone(),
            host: self.host().to_owned(),
            loaded: Vec::new(),
            cancel: None,
            spill: self.temp_directory.clone(),
            locked: false,
        }))
    }

    /// Opens an in-memory connection limited to `location`, its configuration locked.
    fn connect_files(&self, location: &Path) -> Result<Box<dyn DatabaseConnection>, PortError> {
        let connection = files::limited(self.config()?, location)?;
        Ok(Box::new(RealConnection {
            connection,
            extension_dir: self.extension_dir.clone(),
            host: self.host().to_owned(),
            loaded: Vec::new(),
            cancel: None,
            spill: self.temp_directory.clone(),
            locked: false,
        }))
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
    /// The load registry: every extension loaded, with the version DuckDB reports.
    loaded: Vec<LoadedExtension>,
    /// The token every statement watches, once [`DatabaseConnection::interrupt_on`] set it.
    cancel: Option<CancelToken>,
    /// The database's spill directory, inside which a locked session spills (MG-REQ-0134.3).
    spill: Option<PathBuf>,
    /// Whether [`DatabaseConnection::lock`] locked the session.
    locked: bool,
}

impl RealConnection {
    /// Returns whether `extension` is installed and the version DuckDB reports for it.
    fn status(&self, extension: Extension) -> Result<(bool, String), PortError> {
        let name = extension.name();
        self.connection
            .query_row(STATUS.as_str(), [name, name], |row| {
                Ok((row.get::<_, bool>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(failed)
    }

    /// Makes `catalog`, just attached read-write, name the place its data has today
    /// (MG-REQ-0530.2). A store without all its data is not left attached (MG-REQ-0530.3).
    fn settle(&mut self, catalog: &DuckLakeCatalog) -> Result<(), PortError> {
        name_new_place(self, &RealFileSystem, catalog).inspect_err(|_| {
            let alias = quote_identifier(&catalog.alias);
            // The store is unusable either way: the first failure is the one to tell.
            let _ = self.execute(&sql!("DETACH {alias}", alias), &[]);
        })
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
            loaded: self.loaded.clone(),
            cancel: self.cancel.clone(),
            spill: self.spill.clone(),
            locked: self.locked,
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
        let (installed, _) = self.status(extension)?;
        if !installed {
            // Made here, so that a cache that cannot be written keeps its kind.
            std::fs::create_dir_all(&self.extension_dir)
                .map_err(|error| files::place(Operation::Create, &self.extension_dir).io(&error))?;
            self.connection
                .execute_batch(sql!("INSTALL {quoted}", quoted).as_str())
                .map_err(|_| PortError::ExtensionUnavailable {
                    extension: name.to_owned(),
                    host: self.host.clone(),
                    cache_dir: self.extension_dir.clone(),
                })?;
        }
        self.connection
            .execute_batch(sql!("LOAD {quoted}", quoted).as_str())
            .map_err(|error| not_loaded(extension, &self.extension_dir, error))?;
        let (_, version) = self.status(extension)?;
        self.loaded.retain(|loaded| loaded.extension != extension);
        self.loaded.push(LoadedExtension { extension, version });
        Ok(())
    }

    fn loaded_extensions(&self) -> Vec<LoadedExtension> {
        self.loaded.clone()
    }

    fn attach_ducklake(&mut self, catalog: &DuckLakeCatalog) -> Result<(), PortError> {
        let metadata = format!("ducklake:{}", verified_catalog(&catalog.metadata)?);
        self.load_extension(Extension::DuckLake)?;
        let alias = quote_identifier(&catalog.alias);
        let placed = catalog.placed();
        let attach = sql!("ATTACH ? AS {alias} ({placed})", alias, placed);
        self.connection
            .execute(
                attach.as_str(),
                [metadata.as_str(), catalog.data_path.as_str()],
            )
            .map_err(|error| placed_elsewhere(catalog, failed(error)))?;
        self.settle(catalog)
    }

    fn attach_ducklake_encrypted(
        &mut self,
        catalog: &DuckLakeCatalog,
        access: &DuckLakeAccess,
    ) -> Result<(), PortError> {
        let metadata = format!("ducklake:{}", verified_catalog(&catalog.metadata)?);
        self.load_extension(Extension::Httpfs)?;
        self.load_extension(Extension::DuckLake)?;
        let alias = quote_identifier(&catalog.alias);
        let mut params = vec![
            duckdb::types::Value::Text(metadata),
            duckdb::types::Value::Text(catalog.data_path.clone()),
        ];
        // Data inlining stays off, so that no row is kept in the catalog instead of in an
        // encrypted data file.
        let mut options = catalog.placed();
        options.push(&sql!(", ENCRYPTED, DATA_INLINING_ROW_LIMIT 0"));
        if access.read_only {
            options.push(&sql!(", READ_ONLY"));
        }
        if let Some(snapshot) = access.snapshot {
            options.push(&sql!(", SNAPSHOT_VERSION ?"));
            params.push(duckdb::types::Value::BigInt(snapshot));
        }
        let attach = sql!("ATTACH ? AS {alias} ({options})", alias, options);
        self.connection
            .execute(attach.as_str(), duckdb::params_from_iter(params))
            .map_err(|error| {
                if error.to_string().contains(NOT_ENCRYPTED) {
                    PortError::UnencryptedCatalog {
                        catalog: catalog.metadata.clone(),
                    }
                } else {
                    placed_elsewhere(catalog, failed(error))
                }
            })?;
        if access.read_only {
            Ok(())
        } else {
            self.settle(catalog)
        }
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

/// The words of DuckLake's refusal to attach an unencrypted catalog with `ENCRYPTED`.
const NOT_ENCRYPTED: &str = "the database is not encrypted but we requested an encrypted database";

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
    PortError::Failed(message!("ports-duckdb-cannot-run", error))
}
