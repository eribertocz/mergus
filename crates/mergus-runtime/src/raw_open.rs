//! Opening the catalogs of raw and ops encrypted (MG-REQ-0515).

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use arrow::record_batch::RecordBatch;
use mergus_adapter::AdapterError;
use mergus_adapter_ducklake::{DuckLakeAdapter, DuckLakeError, latest_snapshot};
use mergus_ports::{
    CancelToken, Clock, Database, DatabaseConnection, DatabaseLocation, DuckLakeAccess,
    DuckLakeCatalog, Extension, FileSystem, LoadedExtension, Place, PortError, PortName,
    ResultColumn, SessionLock, SqlValue, verified_catalog,
};

use crate::{Catalog, RawError, RawSnapshot, SqlCatalog, StepFailure, Zone, ZoneStorage};

/// The name the raw catalog is attached as, so that its tables read `raw.<table>`.
pub const RAW_ALIAS: &str = "raw";

/// The name the ops catalog is attached as, so that its tables read `ops.<table>`.
pub const OPS_ALIAS: &str = "ops";

/// Opens the DuckLake adapter of the raw zone `storage`, of the project at `root`, with its
/// catalog attached encrypted (MG-REQ-0515.1). `connection` is the resolved value of the
/// catalog secret of a `cloud` zone; it is ignored for `local` and `shared`.
///
/// # Errors
///
/// - [`RawError::CatalogInsideProject`] when a `local` or `shared` catalog resolves inside
///   `root`; nothing is attached (MG-REQ-0515.2);
/// - [`RawError::UnencryptedCatalog`] when the catalog exists and is not encrypted
///   (MG-REQ-0515.3);
/// - [`RawError::MissingConnection`] for a `cloud` zone without `connection`;
/// - [`RawError::Storage`] when the catalog cannot be attached.
pub fn open_raw(
    database: &dyn Database,
    files: &dyn FileSystem,
    storage: &ZoneStorage,
    root: &Path,
    connection: Option<&str>,
    clock: Arc<dyn Clock>,
) -> Result<DuckLakeAdapter, RawError> {
    let catalog = zone_catalog(files, storage, root, connection, Zone::Raw)?;
    open_catalog(database, storage, &catalog, clock, Zone::Raw)
}

/// Opens the DuckLake adapter of the ops zone `storage`, which holds `ops.loads`, with the
/// checks of [`open_raw`]: its catalog is attached encrypted as [`OPS_ALIAS`], and refused
/// when it is unencrypted or a local one inside `root`.
///
/// # Errors
///
/// Fails as [`open_raw`] does, the errors naming the ops catalog.
pub fn open_ops(
    database: &dyn Database,
    files: &dyn FileSystem,
    storage: &ZoneStorage,
    root: &Path,
    connection: Option<&str>,
    clock: Arc<dyn Clock>,
) -> Result<DuckLakeAdapter, RawError> {
    let catalog = zone_catalog(files, storage, root, connection, Zone::Ops)?;
    open_catalog(database, storage, &catalog, clock, Zone::Ops)
}

/// Opens `catalog`, of the zone `zone` stored as `storage`, encrypted.
fn open_catalog(
    database: &dyn Database,
    storage: &ZoneStorage,
    catalog: &DuckLakeCatalog,
    clock: Arc<dyn Clock>,
    zone: Zone,
) -> Result<DuckLakeAdapter, RawError> {
    DuckLakeAdapter::open(&Encrypted(database), catalog, clock).map_err(|error| {
        if is_unencrypted(&error) {
            RawError::UnencryptedCatalog {
                zone,
                catalog: storage.catalog.name().to_owned(),
            }
        } else {
            RawError::Storage(error)
        }
    })
}

/// The DuckLake catalog of the raw zone `storage`, of the project at `root`, attached as
/// [`RAW_ALIAS`]. `connection` is the resolved value of the catalog secret of a `cloud`
/// zone; it is ignored for `local` and `shared`. A local catalog path is resolved through
/// the symbolic links of `files`. Nothing is attached.
///
/// # Errors
///
/// - [`RawError::CatalogInsideProject`] when a `local` or `shared` catalog resolves inside
///   `root` (MG-REQ-0515.2);
/// - [`RawError::MissingConnection`] for a `cloud` zone without `connection`;
/// - [`RawError::UnverifiedTls`] for a `cloud` zone whose connection is not local and sets an
///   `sslmode` other than `verify-full` (MG-REQ-1052.1).
pub fn raw_catalog(
    files: &dyn FileSystem,
    storage: &ZoneStorage,
    root: &Path,
    connection: Option<&str>,
) -> Result<DuckLakeCatalog, RawError> {
    zone_catalog(files, storage, root, connection, Zone::Raw)
}

/// The DuckLake catalog of `zone`, stored as `storage`, attached as the zone's name.
fn zone_catalog(
    files: &dyn FileSystem,
    storage: &ZoneStorage,
    root: &Path,
    connection: Option<&str>,
    zone: Zone,
) -> Result<DuckLakeCatalog, RawError> {
    if let Catalog::DuckDb { file } | Catalog::Sqlite { file } = &storage.catalog {
        check_outside(files, file, root, &storage.catalog, zone)?;
    }
    let metadata = storage
        .catalog
        .attach(connection)
        .and_then(|attach| attach.strip_prefix("ducklake:").map(str::to_owned))
        .ok_or_else(|| RawError::MissingConnection {
            zone,
            secret: storage.catalog.name().to_owned(),
        })?;
    verified_catalog(&metadata).map_err(|error| RawError::UnverifiedTls {
        zone,
        secret: storage.catalog.name().to_owned(),
        error,
    })?;
    let alias = match zone {
        Zone::Ops => OPS_ALIAS,
        Zone::Raw | Zone::Gold => RAW_ALIAS,
    };
    Ok(DuckLakeCatalog {
        alias: alias.to_owned(),
        metadata,
        data_path: storage.data_path.clone(),
    })
}

/// The snapshot of raw every segment of a run reads (MG-REQ-0704): the latest snapshot of
/// `adapter`, taken once after the extractions; `None` when raw has no commit of Mergus yet.
///
/// # Errors
///
/// Fails with [`RawError::Storage`] when the snapshots cannot be read.
pub fn raw_snapshot(adapter: &DuckLakeAdapter) -> Result<Option<i64>, RawError> {
    Ok(adapter.latest_snapshot()?)
}

/// Takes the snapshot of raw for stage 5 (MG-REQ-0704): once the extractions are done, a
/// session of `database` attaches `raw` encrypted and read-only, and reads its latest
/// snapshot. A failure names the catalog by [`SqlCatalog::name`], never by its resolved
/// connection.
#[must_use]
pub fn take_raw_snapshot<'a>(database: &'a dyn Database, raw: SqlCatalog) -> RawSnapshot<'a> {
    Box::new(move || {
        let failure = |error: RawError| StepFailure {
            name: RAW_ALIAS.to_owned(),
            code: error.code(),
            message: raw.redact(&error.to_string()),
        };
        // DuckDB's text can hold the catalog's connection: only its kind is kept.
        let port = |error: PortError| match error {
            PortError::UnencryptedCatalog { .. } => RawError::UnencryptedCatalog {
                zone: Zone::Raw,
                catalog: raw.name.clone(),
            },
            other => {
                let message = format!(
                    "the raw catalog `{}` cannot be attached read-only: {}",
                    raw.name,
                    attach_kind(&other)
                );
                RawError::Storage(DuckLakeError::Port(PortError::Failed(message)).into())
            }
        };
        let access = DuckLakeAccess {
            read_only: true,
            snapshot: None,
        };
        let mut session = database
            .connect(&DatabaseLocation::InMemory)
            .map_err(|error| failure(port(error)))?;
        session
            .attach_ducklake_encrypted(&raw.catalog, &access)
            .map_err(|error| failure(port(error)))?;
        latest_snapshot(session.as_mut(), &raw.catalog.alias)
            .map_err(|error| failure(RawError::Storage(error)))
    })
}

/// The failure `error` of attaching the catalog `name`, of the same kind (MG-REQ-0153), without
/// DuckDB's text, which can hold the catalog's connection.
pub(crate) fn attach_kind_at(name: &str, error: &PortError) -> PortError {
    let place = Place::new(PortName::Database, "attach", name);
    match error {
        PortError::NotFound(_) => PortError::NotFound(place),
        PortError::AccessDenied(_) => PortError::AccessDenied(place.because("")),
        PortError::StorageFull(_) => PortError::StorageFull(place.because("")),
        PortError::Unreachable(_) => PortError::Unreachable(place.because("")),
        PortError::Undecodable(_) => PortError::Undecodable(place.because("")),
        PortError::TimedOut { after, .. } => PortError::TimedOut {
            place,
            after: *after,
        },
        other => place.failed(attach_kind(other)),
    }
}

/// The kind of the failure `error` of an attach, without its text.
pub(crate) fn attach_kind(error: &PortError) -> &'static str {
    match error {
        PortError::NotFound(_) => "it was not found",
        PortError::ExtensionUnavailable { .. } => "its DuckDB extension is unavailable",
        PortError::UnencryptedCatalog { .. } => "it is not encrypted",
        _ => "the connection failed",
    }
}

/// Fails when the catalog file `file` of `zone` resolves inside `root` (MG-REQ-0515.2).
/// Both paths are resolved through the symbolic links of `files` first.
fn check_outside(
    files: &dyn FileSystem,
    file: &str,
    root: &Path,
    catalog: &Catalog,
    zone: Zone,
) -> Result<(), RawError> {
    let root = normalize(root);
    if !resolved(files, &root.join(file)).starts_with(resolved(files, &root)) {
        return Ok(());
    }
    let project = root
        .file_name()
        .map_or_else(|| "project".into(), |name| name.to_string_lossy());
    let file_name = match catalog {
        Catalog::Sqlite { .. } => "catalog.sqlite",
        Catalog::DuckDb { .. } | Catalog::Postgres { .. } => "catalog.ducklake",
    };
    let parent = root.parent().unwrap_or(&root);
    let suggestion = parent.join(format!("{project}-{zone}")).join(file_name);
    Err(RawError::CatalogInsideProject {
        zone,
        path: file.to_owned(),
        suggestion: suggestion.display().to_string(),
    })
}

/// `path` as `files` reaches it: its longest part that `files` resolves, every symbolic
/// link followed, then the parts that do not exist yet, normalized.
fn resolved(files: &dyn FileSystem, path: &Path) -> PathBuf {
    for existing in path.ancestors() {
        if existing.as_os_str().is_empty() {
            break;
        }
        if let Ok(canonical) = files.canonicalize(existing) {
            let rest = path.strip_prefix(existing).unwrap_or(Path::new(""));
            return normalize(&canonical.join(rest));
        }
    }
    normalize(path)
}

/// `path` with its `.` parts dropped and each `..` part removing the part before it.
fn normalize(path: &Path) -> PathBuf {
    let mut normal = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normal.pop();
            }
            other => normal.push(other),
        }
    }
    normal
}

/// Whether `error` is the port's refusal of an unencrypted catalog.
pub(crate) fn is_unencrypted(error: &AdapterError) -> bool {
    let AdapterError::Storage(inner) = error else {
        return false;
    };
    matches!(
        inner.downcast_ref::<DuckLakeError>(),
        Some(DuckLakeError::Port(PortError::UnencryptedCatalog { .. }))
    )
}

/// A `Database` whose connections attach every DuckLake catalog encrypted.
pub(crate) struct Encrypted<'a>(pub(crate) &'a dyn Database);

impl Database for Encrypted<'_> {
    fn connect(
        &self,
        location: &DatabaseLocation,
    ) -> Result<Box<dyn DatabaseConnection>, PortError> {
        Ok(Box::new(EncryptedConnection(self.0.connect(location)?)))
    }
}

/// A connection of [`Encrypted`].
struct EncryptedConnection(Box<dyn DatabaseConnection>);

impl DatabaseConnection for EncryptedConnection {
    fn interrupt_on(&mut self, cancel: &CancelToken) {
        self.0.interrupt_on(cancel);
    }

    fn lock(&mut self, lock: &SessionLock) -> Result<(), PortError> {
        self.0.lock(lock)
    }

    fn query_arrow_each(
        &mut self,
        sql: &str,
        params: &[SqlValue],
        each: &mut dyn FnMut(RecordBatch) -> Result<(), PortError>,
    ) -> Result<(), PortError> {
        self.0.query_arrow_each(sql, params, each)
    }

    fn execute(&mut self, sql: &str, params: &[SqlValue]) -> Result<usize, PortError> {
        self.0.execute(sql, params)
    }

    fn query_arrow(
        &mut self,
        sql: &str,
        params: &[SqlValue],
    ) -> Result<Vec<RecordBatch>, PortError> {
        self.0.query_arrow(sql, params)
    }

    fn append_arrow(&mut self, table: &str, batch: &RecordBatch) -> Result<(), PortError> {
        self.0.append_arrow(table, batch)
    }

    /// Attaches `catalog` encrypted, read-write: raw is never attached otherwise
    /// (MG-REQ-0515.3).
    fn attach_ducklake(&mut self, catalog: &DuckLakeCatalog) -> Result<(), PortError> {
        self.0
            .attach_ducklake_encrypted(catalog, &DuckLakeAccess::default())
    }

    fn attach_ducklake_encrypted(
        &mut self,
        catalog: &DuckLakeCatalog,
        access: &DuckLakeAccess,
    ) -> Result<(), PortError> {
        self.0.attach_ducklake_encrypted(catalog, access)
    }

    fn load_extension(&mut self, extension: Extension) -> Result<(), PortError> {
        self.0.load_extension(extension)
    }

    fn loaded_extensions(&self) -> Vec<LoadedExtension> {
        self.0.loaded_extensions()
    }

    fn describe(&mut self, sql: &str, params: &[SqlValue]) -> Result<Vec<ResultColumn>, PortError> {
        self.0.describe(sql, params)
    }

    fn create_empty_table(
        &mut self,
        schema: Option<&str>,
        table: &str,
        columns: &[ResultColumn],
    ) -> Result<(), PortError> {
        self.0.create_empty_table(schema, table, columns)
    }
}

#[cfg(test)]
mod tests {
    use mergus_ports::{Database, DatabaseLocation, ResultColumn, SqlValue};
    use mergus_sim::{DatabaseFaults, SimDatabase};

    use super::Encrypted;

    #[test]
    fn encrypted_connection_forwards_describe_and_create_empty_table() {
        let inner = SimDatabase::new(0, DatabaseFaults::default());
        let columns = vec![ResultColumn {
            name: "id".to_owned(),
            data_type: "BIGINT".to_owned(),
        }];
        let params = vec![SqlValue::Date(0)];
        inner.record_describe("SELECT id FROM raw.t", params.clone(), columns.clone());
        let mut connection = Encrypted(&inner)
            .connect(&DatabaseLocation::InMemory)
            .unwrap();
        connection
            .create_empty_table(Some("raw"), "t", &columns)
            .unwrap();
        assert_eq!(
            connection
                .describe("SELECT id FROM raw.t", &params)
                .unwrap(),
            columns
        );
        assert_eq!(
            inner.created(),
            [(Some("raw".to_owned()), "t".to_owned(), columns)]
        );
        assert_eq!(
            inner.described(),
            [("SELECT id FROM raw.t".to_owned(), params)]
        );
        // The default `create_empty_table` would run DDL through `execute` instead.
        assert!(inner.executed().is_empty());
    }
}
