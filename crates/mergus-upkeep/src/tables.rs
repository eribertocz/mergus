//! The tables the current manifests of a copy pin, read at their pinned versions
//! (MG-REQ-1551.3) through DuckDB, whose extension is loaded only from the cache
//! (MG-REQ-1551.7).

use std::io::Write as _;
use std::path::{Path, PathBuf};

use mergus_adapter_ducklake::{STORE, qualified_table, store_catalog};
use mergus_contracts::generated::mergus_manifest_v1::{MergusManifest, PinKind, Table};
use mergus_contracts::{Diagnostic, Text, text};
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, DuckLakeAccess, DuckLakeCatalog, Extension,
    FileSystem, PortError, SqlValue, message, quote_literal, sql,
};
use mergus_project::{Catalog, Warehouse};

use crate::UpkeepPorts;

/// The code of a table version that cannot be read (MG-REQ-1551.4).
const UNREADABLE: &str = "MG-1503";

/// Why the catalog of a copy cannot be read.
pub(crate) struct Unread {
    pub(crate) reason: Text,
    /// Whether it is the cache that lacks something, and not the copy.
    cache: bool,
}

impl Unread {
    /// What to do: some command reads the gold, and fetches the extension.
    pub(crate) fn hint(&self) -> Option<Text> {
        self.cache.then(|| text!("upkeep-fetch-extension"))
    }
}

impl From<Text> for Unread {
    fn from(reason: Text) -> Self {
        Self {
            reason,
            cache: false,
        }
    }
}

/// The end of the name of the file that SQLite keeps beside a database, with changes that belong to
/// it.
const BESIDE: &str = "-wal";

/// The finding of each table that `manifest`, the current one of an environment whose
/// store is `warehouse`, pins at a version the copy cannot read.
pub(crate) fn unreadable(
    ports: UpkeepPorts<'_>,
    warehouse: &Warehouse,
    manifest: &MergusManifest,
    scratch: &Path,
) -> Vec<Diagnostic> {
    let pinned: Vec<(&Table, &str)> = manifest
        .tables
        .iter()
        .filter(|table| table.pin.kind == PinKind::DucklakeSnapshot)
        .map(|table| (table, table.pin.snapshot_id.as_deref().unwrap_or_default()))
        .collect();
    if pinned.is_empty() {
        return Vec::new();
    }
    let finding = |table: &Table, reason: Text| {
        Diagnostic::of_code(
            UNREADABLE,
            text!(
                "upkeep-version-unreadable",
                manifest = &manifest.manifest_id,
                table = &table.name,
                reason
            ),
        )
    };
    match attached(ports, warehouse, &scratch.join(&manifest.manifest_id)) {
        Ok(mut connection) => pinned
            .iter()
            .filter_map(|(table, snapshot)| {
                let read = rows(connection.as_mut(), &table.physical, snapshot);
                read.err().map(|reason| finding(table, reason))
            })
            .collect(),
        Err(unread) => pinned
            .iter()
            .map(|(table, _)| {
                let mut found = finding(table, unread.reason.clone());
                found.hint = unread.hint().or(found.hint);
                found
            })
            .collect(),
    }
}

/// Reads every row of the table `physical` at `snapshot`, and keeps none.
fn rows(
    connection: &mut dyn DatabaseConnection,
    physical: &str,
    snapshot: &str,
) -> Result<(), Text> {
    let version: i64 = snapshot
        .parse()
        .map_err(|_| text!("upkeep-not-a-snapshot", snapshot))?;
    let table = qualified_table(STORE, physical);
    let sql = sql!("SELECT * FROM {table} AT (VERSION => ?)", table);
    connection
        .query_arrow_each(&sql, &[SqlValue::Integer(version)], &mut |_| Ok(()))
        .map_err(|error| error.text())
}

/// A connection where the store of `warehouse` is attached, from a copy of its file in
/// `scratch`: attaching a DuckLake catalog may write to it.
fn attached(
    ports: UpkeepPorts<'_>,
    warehouse: &Warehouse,
    scratch: &Path,
) -> Result<Box<dyn DatabaseConnection>, Unread> {
    let Catalog::Sqlite { file } = &warehouse.catalog else {
        return Err(text!("upkeep-no-catalog").into());
    };
    let database = ports.database.ok_or_else(|| Unread {
        reason: text!("upkeep-no-cache"),
        cache: true,
    })?;
    let said = |error: PortError| error.text::<Text, _>();
    let spilling = database.spilling_to(scratch);
    let database: &dyn Database = spilling.as_deref().unwrap_or(database);
    let mut connection = database
        .connect(&DatabaseLocation::InMemory)
        .map_err(said)?;
    // The files of an encrypted catalog are read with the crypto module of `httpfs`.
    let mut extensions = vec![Extension::Sqlite, Extension::DuckLake];
    if warehouse.encrypted {
        extensions.push(Extension::Httpfs);
    }
    for extension in extensions {
        load_cached(connection.as_mut(), extension)?;
    }
    let copied = duplicate(ports.files, file, scratch).map_err(said)?;
    let copied = Warehouse {
        catalog: Catalog::Sqlite { file: copied },
        ..warehouse.clone()
    };
    let catalog = store_catalog(&copied, None).ok_or_else(|| text!("upkeep-no-catalog"))?;
    placed_here(connection.as_mut(), &catalog).map_err(said)?;
    let access = DuckLakeAccess {
        read_only: true,
        snapshot: None,
    };
    connection
        .attach_ducklake(&catalog, &access)
        .map_err(said)?;
    Ok(connection)
}

/// Writes in `catalog`, a copy of the file of a store, where the data of that store is today: it
/// remembers the place the data had where it was copied from.
fn placed_here(
    connection: &mut dyn DatabaseConnection,
    catalog: &DuckLakeCatalog,
) -> Result<(), PortError> {
    let file = quote_literal(catalog.sqlite().unwrap_or_default());
    connection.execute(&sql!("ATTACH {file} AS copied (TYPE sqlite)", file), &[])?;
    let place = [SqlValue::Text(catalog.written_data_path())];
    connection.execute(
        &sql!("UPDATE copied.ducklake_metadata SET value = ? WHERE key = 'data_path'"),
        &place,
    )?;
    connection.execute(&sql!("DETACH copied"), &[]).map(|_| ())
}

/// Loads `extension` when the cache holds it; nothing is ever downloaded (MG-REQ-1551.7).
pub(crate) fn load_cached(
    connection: &mut dyn DatabaseConnection,
    extension: Extension,
) -> Result<(), Unread> {
    let name = extension.name();
    let installed = connection
        .query_arrow(
            // DuckDB lists `sqlite` as `sqlite_scanner`, with that name among its aliases.
            &sql!(
                "SELECT 1 FROM duckdb_extensions() \
                 WHERE (extension_name = ? OR list_contains(aliases, ?)) AND installed"
            ),
            &[name, name].map(|name| SqlValue::Text(name.to_owned())),
        )
        .map_err(|error| error.text::<Text, _>())?;
    if installed.iter().all(|batch| batch.num_rows() == 0) {
        return Err(Unread {
            reason: text!("upkeep-extension-not-cached", name),
            cache: true,
        });
    }
    connection
        .load_extension(extension)
        .map_err(|error| error.text::<Text, _>().into())
}

/// Copies the database file `path`, with the file of its latest changes when it has one, into
/// `directory`, and returns the path of the copy.
///
/// # Errors
///
/// Fails when a file cannot be read or written.
pub(crate) fn duplicate(
    files: &dyn FileSystem,
    path: &Path,
    directory: &Path,
) -> Result<PathBuf, PortError> {
    files.create_dir_all(directory)?;
    let copy = directory.join(path.file_name().unwrap_or_default());
    copy_file(files, path, &copy)?;
    let beside = with_suffix(path, BESIDE);
    if files.exists(&beside)? {
        copy_file(files, &beside, &with_suffix(&copy, BESIDE))?;
    }
    Ok(copy)
}

/// Copies the file `from`, of any size, to `to`.
fn copy_file(files: &dyn FileSystem, from: &Path, to: &Path) -> Result<(), PortError> {
    let (mut read, mut write) = (files.open(from)?, files.create(to)?);
    std::io::copy(&mut read, &mut write)
        .and_then(|_| write.flush())
        .map_err(|error| {
            PortError::Failed(message!("upkeep-not-copied", path = from.display(), error))
        })
}

/// `path` with `suffix` after its whole name.
fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}
