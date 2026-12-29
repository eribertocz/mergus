//! The lock of a run that another computer sees (MG-REQ-0540.4): one of the PostgreSQL that keeps
//! the store, which the server frees when the connection of the run ends.

use std::path::Path;

use arrow::array::AsArray as _;
use mergus_adapter_ducklake::store_catalog;
use mergus_contracts::hash::sha256_hex;
use mergus_load::{InputError, catalog_connection};
use mergus_ports::{
    Clock, Database, DatabaseConnection, DatabaseLocation, DuckLakeCatalog, Extension, FileSystem,
    PortError, SqlText, SqlValue, message, quote_literal, sql, verified_catalog,
};
use mergus_project::Warehouse;
use mergus_security::ExposeSecret as _;

use super::RunError;
use super::work_zone::runs_ended;
use crate::CyclePorts;

/// The lock of a run, held while this value lives.
pub struct SharedLock {
    _session: Box<dyn DatabaseConnection>,
}

impl std::fmt::Debug for SharedLock {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("SharedLock").finish_non_exhaustive()
    }
}

/// The store of `warehouse`, of the project at `root`, when other computers see it: its catalog is
/// in PostgreSQL. `None` for one in SQLite.
///
/// # Errors
///
/// Fails when the secret of its connection does not resolve.
pub fn shared_store(
    ports: &CyclePorts<'_>,
    root: &Path,
    warehouse: &Warehouse,
) -> Result<Option<DuckLakeCatalog>, InputError> {
    let secrets = ports.catalog_secrets();
    let connection = catalog_connection(warehouse, &secrets, ports.files, root)?;
    Ok(connection.and_then(|value| store_catalog(warehouse, Some(value.expose_secret()))))
}

/// Whether the run `run_id` of another computer ended: its lock can be taken (MG-REQ-0540.4).
#[must_use]
pub fn ended(database: &dyn Database, catalog: &DuckLakeCatalog, run_id: &str) -> bool {
    matches!(shared_lock(database, catalog, run_id), Ok(Some(_)))
}

/// Takes the lock of the run `run_id` in the PostgreSQL of `catalog`; `None` when `catalog` is in
/// SQLite, or when another process holds that lock.
///
/// # Errors
///
/// Fails with [`PortError::Contended`] while another computer moves the catalog (MG-REQ-0535.1),
/// and as the database does; the connection is in no error.
pub fn shared_lock(
    database: &dyn Database,
    catalog: &DuckLakeCatalog,
    run_id: &str,
) -> Result<Option<SharedLock>, PortError> {
    lock(database, catalog, Asked::Run(run_id))
}

/// Waits for the runs of the work folder `work` to end, and then holds the PostgreSQL of `catalog`
/// alone, while its catalog moves (MG-REQ-0535.1). `None` when a run is still under way, or the store is not free.
///
/// # Errors
///
/// Fails when the locks of the runs cannot be read.
pub fn store_alone(
    (files, clock): (&dyn FileSystem, &dyn Clock),
    work: &Path,
    database: Option<&dyn Database>,
    catalog: &DuckLakeCatalog,
) -> Result<Option<Option<SharedLock>>, RunError> {
    if !runs_ended(files, clock, work)? {
        return Ok(None);
    }
    let shared = database.map(|database| hold_store(database, catalog));
    Ok(shared.transpose().ok().map(Option::flatten))
}

/// Holds the PostgreSQL of `catalog` alone, while its catalog moves (MG-REQ-0535.1); `None` when it
/// is in SQLite.
///
/// # Errors
///
/// Fails with [`PortError::Contended`] while a run of any computer writes in it, and as the
/// database does; the connection is in no error.
fn hold_store(
    database: &dyn Database,
    catalog: &DuckLakeCatalog,
) -> Result<Option<SharedLock>, PortError> {
    lock(database, catalog, Asked::Store)
}

/// What is locked.
enum Asked<'a> {
    /// A run, and with every other run the store.
    Run(&'a str),
    /// The store, against every run.
    Store,
}

/// The name of the lock of the store.
const MOVE: &str = "catalog move";

fn lock(
    database: &dyn Database,
    catalog: &DuckLakeCatalog,
    asked: Asked<'_>,
) -> Result<Option<SharedLock>, PortError> {
    if catalog.postgres().is_none() {
        return Ok(None);
    }
    let mut session = session(database, catalog)?;
    let contended = |detail: &str| PortError::Contended {
        detail: detail.to_owned(),
    };
    let store = key(MOVE);
    match asked {
        Asked::Run(run_id) => {
            let shared = sql!(
                "SELECT pg_try_advisory_xact_lock_shared({store}) AS taken",
                store
            );
            if !locked(session.as_mut(), &shared)? {
                return Err(contended("another computer moves the catalog"));
            }
            if !locked(session.as_mut(), &alone(key(run_id)))? {
                return Ok(None);
            }
        }
        Asked::Store => {
            if !locked(session.as_mut(), &alone(store))? {
                return Err(contended("a run writes in the store"));
            }
        }
    }
    Ok(Some(SharedLock { _session: session }))
}

/// A transaction in the PostgreSQL of `catalog`.
fn session(
    database: &dyn Database,
    catalog: &DuckLakeCatalog,
) -> Result<Box<dyn DatabaseConnection>, PortError> {
    let metadata = verified_catalog(&catalog.metadata)?;
    let connection = metadata.strip_prefix("postgres:").unwrap_or(&metadata);
    let mut session = database.connect(&DatabaseLocation::InMemory)?;
    session.load_extension(Extension::Postgres)?;
    let attached = session.execute(
        &sql!("ATTACH ? AS mergus_locks (TYPE postgres)"),
        &[SqlValue::Text(connection.to_owned())],
    );
    // Its text can hold the connection.
    attached.map_err(|_| PortError::Failed(message!("cycle-store-not-connected")))?;
    // The lock is of a transaction, so that no other statement can end the session that holds it.
    session.execute(&sql!("BEGIN"), &[])?;
    Ok(session)
}

/// Whether `statement`, run in PostgreSQL itself, took its lock.
fn locked(session: &mut dyn DatabaseConnection, statement: &SqlText) -> Result<bool, PortError> {
    let take = sql!("SELECT taken FROM postgres_query('mergus_locks', ?)");
    let batches = session.query_arrow(&take, &[SqlValue::Text(statement.as_str().to_owned())])?;
    Ok(batches.first().is_some_and(|batch| {
        let column = batch.column(0).as_boolean_opt();
        column.is_some_and(|column| !column.is_empty() && column.value(0))
    }))
}

/// Takes the lock `key` against everyone.
fn alone(key: SqlText) -> SqlText {
    sql!("SELECT pg_try_advisory_xact_lock({key}) AS taken", key)
}

/// The number of the lock of `name`: PostgreSQL names a lock by one of 64 bits.
fn key(name: &str) -> SqlText {
    let hash = sha256_hex(format!("mergus {name}").as_bytes());
    let bits = u64::from_str_radix(&hash[..16], 16).unwrap_or_default();
    quote_literal(&i64::from_ne_bytes(bits.to_ne_bytes()).to_string())
}
