//! Opening the store of a project (MG-REQ-0532), to write it or only to read it.

use std::path::Path;
use std::sync::Arc;

use mergus_adapter_ducklake::{DuckLakeAdapter, DuckLakeError, latest_snapshot, store_catalog};
use mergus_contracts::Told;
use mergus_plan::StepFailure;
use mergus_ports::{
    Clock, Database, DatabaseConnection, DatabaseLocation, DuckLakeAccess, FileSystem, Message,
    PortError, message,
};
use mergus_project::{Catalog, Configuration, Warehouse};
use mergus_security::{ExposeSecret, Reference, SecretPlaces, SecretString};

use crate::{CatalogSecrets, InputError, RawError, RawSnapshot, SqlCatalog};

/// The schema of the data as it arrived, the first part of the name of each of its tables.
pub const RAW: &str = "raw";

/// The store of the project at `root` as `configuration` sees it, with the secret of a catalog
/// in PostgreSQL resolved. Nothing is opened.
///
/// # Errors
///
/// - [`InputError::Secret`] when the secret has no value;
/// - [`InputError::Raw`] when its reference is malformed.
pub fn store_of(
    configuration: &Configuration,
    root: &Path,
    secrets: &CatalogSecrets<'_>,
    files: &dyn FileSystem,
) -> Result<SqlCatalog, InputError> {
    let warehouse = configuration.warehouse(root);
    let secret = catalog_connection(&warehouse, secrets, files, root)?;
    let connection = secret.as_ref().map(ExposeSecret::expose_secret);
    let name = warehouse.catalog.name();
    let catalog = store_catalog(&warehouse, connection)
        .ok_or_else(|| InputError::Raw(RawError::MissingConnection(name.clone())))?;
    Ok(SqlCatalog { catalog, name })
}

/// The value of the secret of the catalog of `warehouse` when it is in PostgreSQL, kept in a
/// [`SecretString`], which is zeroized when dropped (MG-REQ-1002). A secret file is one of
/// `files`, a relative path starting at `root`, the project folder (MG-REQ-1008.4).
///
/// # Errors
///
/// Fails when the reference is malformed or its secret has no value.
pub fn catalog_connection(
    warehouse: &Warehouse,
    secrets: &CatalogSecrets<'_>,
    files: &dyn FileSystem,
    root: &Path,
) -> Result<Option<SecretString>, InputError> {
    let Catalog::Postgres { secret } = &warehouse.catalog else {
        return Ok(None);
    };
    let reference = Reference::parse(secret)
        .ok_or_else(|| InputError::Raw(RawError::MissingConnection(secret.clone())))?;
    let places = SecretPlaces {
        environment: secrets.environment,
        keychain: secrets.keychain,
        files,
        root,
        witness: secrets.witness,
    };
    let value = places
        .resolve(&reference, "warehouse.catalog")
        .map_err(InputError::Secret)?;
    Ok(Some(value))
}

/// Whether the store with the catalog `catalog` can hold a table: a file that does not exist was
/// never written. One that cannot be looked at is opened, which says why.
#[must_use]
pub fn written(files: &dyn FileSystem, catalog: &Catalog) -> bool {
    match catalog {
        Catalog::Sqlite { file } => files.exists(file).unwrap_or(true),
        Catalog::Postgres { .. } => true,
    }
}

/// Opens `store` to write it, making it when it does not exist, and gives its adapter.
///
/// # Errors
///
/// Returns [`RawError::Storage`] when its folder cannot be made or it cannot be attached.
pub fn open_store(
    database: &dyn Database,
    files: &dyn FileSystem,
    store: &SqlCatalog,
    clock: Arc<dyn Clock>,
) -> Result<DuckLakeAdapter, RawError> {
    let port = |error: PortError| RawError::Storage(DuckLakeError::Port(error).into());
    if let Some(folder) = store
        .catalog
        .sqlite()
        .and_then(|file| Path::new(file).parent())
    {
        files.create_dir_all(folder).map_err(port)?;
    }
    DuckLakeAdapter::open(database, &store.catalog, clock).map_err(RawError::Storage)
}

/// A session of `database` with `store` attached read-only, at its latest version.
///
/// # Errors
///
/// Returns [`RawError::Storage`] when it cannot be attached. The text of a failure that can hold
/// the connection of a catalog in PostgreSQL is not kept, only its kind.
pub fn read_store(
    database: &dyn Database,
    store: &SqlCatalog,
) -> Result<Box<dyn DatabaseConnection>, RawError> {
    let access = DuckLakeAccess {
        read_only: true,
        snapshot: None,
    };
    let attached = database
        .connect(&DatabaseLocation::InMemory)
        .and_then(|mut session| {
            session.attach_ducklake(&store.catalog, &access)?;
            Ok(session)
        });
    attached.map_err(|error| {
        let told = match error {
            PortError::OtherEncryption { encrypted, .. } => PortError::OtherEncryption {
                catalog: store.name.clone(),
                encrypted,
            },
            error if store.catalog.postgres().is_some() => PortError::Failed(message!(
                "load-store-not-attached",
                catalog = &store.name,
                kind = attach_kind(&error)
            )),
            error => error,
        };
        RawError::Storage(DuckLakeError::Port(told).into())
    })
}

/// Takes the snapshot of the store for stage 5 (MG-REQ-0704): once the extractions are done, a
/// session of `database` attaches it read-only and reads its latest snapshot. A failure names
/// the catalog by [`SqlCatalog::name`], never by its resolved connection.
#[must_use]
pub fn take_raw_snapshot<'a>(database: &'a dyn Database, store: SqlCatalog) -> RawSnapshot<'a> {
    Box::new(move || {
        let read = read_store(database, &store).and_then(|mut session| {
            latest_snapshot(session.as_mut(), &store.catalog.alias).map_err(RawError::Storage)
        });
        read.map_err(|error| raw_failure(&store, &error))
    })
}

/// The failure `error` of a read of raw in `store`, without its resolved connection.
pub(crate) fn raw_failure(store: &SqlCatalog, error: &RawError) -> StepFailure {
    StepFailure {
        name: RAW.to_owned(),
        code: error.code(),
        message: store.redact(&error.text()),
    }
}

/// The kind of the failure `error` of an attach, without its text.
#[must_use]
pub fn attach_kind(error: &PortError) -> Message {
    match error {
        PortError::NotFound(_) => message!("load-attach-not-found"),
        PortError::ExtensionUnavailable { .. } => message!("load-attach-no-extension"),
        _ => message!("load-attach-no-connection"),
    }
}
