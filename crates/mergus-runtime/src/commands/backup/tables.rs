//! The tables the current manifests of a copy pin, read at their pinned versions
//! (MG-REQ-1551.3) through DuckDB, whose extension is loaded only from the cache
//! (MG-REQ-1551.7).

use std::io::Write as _;
use std::path::{Path, PathBuf};

use crate::{Catalog, Zone, ZoneStorage, zone_storage};
use mergus_contracts::generated::mergus_manifest_v1::{MergusManifest, PinKind, Table};
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, Extension, FileSystem, PortError, SqlValue,
    quote_identifier,
};
use mergus_project::Configuration;

use crate::commands::diagnostic::Diagnostic;
use crate::commands::ports::Ports;

/// The code of a table version that cannot be read (MG-REQ-1551.4).
const UNREADABLE: &str = "MG-1503";

/// The name the gold catalog is attached as.
const GOLD: &str = "gold";

/// The fix when no table can be read because the cache lacks an extension.
const FETCH: &str = "Run any command that reads the gold once on this machine, which fetches the \
                     extension into the cache, then verify the copy again.";

/// Why the catalog of a copy cannot be read.
struct Unread {
    reason: String,
    /// Whether it is the cache that lacks something, and not the copy.
    cache: bool,
}

impl From<String> for Unread {
    fn from(reason: String) -> Self {
        Self {
            reason,
            cache: false,
        }
    }
}

/// The files DuckDB or SQLite keep beside a database, with changes that belong to it.
const BESIDE: [&str; 2] = [".wal", "-wal"];

/// The diagnostic of each table that `manifest`, the current one of an environment whose
/// configuration is `seen`, pins at a version the copy cannot read.
pub(super) fn unreadable(
    ports: &Ports<'_>,
    seen: &Configuration,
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
    let finding = |table: &Table, reason: &str| {
        Diagnostic::of_code(
            UNREADABLE,
            format!(
                "the manifest `{}` pins a version of the table `{}` that the copy cannot \
                 read: {reason}",
                manifest.manifest_id, table.name
            ),
        )
    };
    let encrypted = pinned.iter().any(|(table, _)| table.encrypted);
    match attached(ports, seen, encrypted, &scratch.join(&manifest.manifest_id)) {
        Ok(mut connection) => pinned
            .iter()
            .filter_map(|(table, snapshot)| {
                let read = rows(connection.as_mut(), &table.physical, snapshot);
                read.err().map(|reason| finding(table, &reason))
            })
            .collect(),
        Err(unread) => pinned
            .iter()
            .map(|(table, _)| {
                let mut found = finding(table, &unread.reason);
                if unread.cache {
                    found.hint = Some(FETCH.to_owned());
                }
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
) -> Result<(), String> {
    let version: i64 = snapshot
        .parse()
        .map_err(|_| format!("`{snapshot}` is not a DuckLake snapshot"))?;
    let table = format!("{GOLD}.{}", quote_identifier(physical));
    // sql: identifiers quoted by quote_identifier
    let sql = format!("SELECT * FROM {table} AT (VERSION => ?)");
    connection
        .query_arrow_each(&sql, &[SqlValue::Integer(version)], &mut |_| Ok(()))
        .map_err(|error| error.to_string())
}

/// A connection where the gold catalog of `seen` is attached, from a copy of its file in
/// `scratch`: attaching a DuckLake catalog may write to it.
fn attached(
    ports: &Ports<'_>,
    seen: &Configuration,
    encrypted: bool,
    scratch: &Path,
) -> Result<Box<dyn DatabaseConnection>, Unread> {
    let gold = zone_storage(seen)
        .into_iter()
        .find(|storage| storage.zone == Zone::Gold)
        .ok_or_else(|| "the project has no gold".to_owned())?;
    let database = ports.database.ok_or_else(|| Unread {
        reason: "there is no cache directory to load the DuckDB extension `ducklake` from"
            .to_owned(),
        cache: true,
    })?;
    let said = |error: PortError| error.to_string();
    let spilling = database.spilling_to(scratch);
    let database: &dyn Database = spilling.as_deref().unwrap_or(database);
    let mut connection = database
        .connect(&DatabaseLocation::InMemory)
        .map_err(said)?;
    // The files of an encrypted catalog are read with the crypto module of `httpfs`.
    let mut extensions = vec![Extension::DuckLake];
    if encrypted {
        extensions.push(Extension::Httpfs);
    }
    for extension in extensions {
        load_cached(connection.as_mut(), extension)?;
    }
    let (file, metadata): (_, fn(PathBuf) -> Catalog) = match &gold.catalog {
        Catalog::DuckDb { file } => (file, |path| Catalog::DuckDb { file: shown(&path) }),
        Catalog::Sqlite { file } => (file, |path| Catalog::Sqlite { file: shown(&path) }),
        Catalog::Postgres { .. } => {
            return Err("its catalog is not in the copy".to_owned().into());
        }
    };
    let copied = duplicate(ports.files, Path::new(file), scratch).map_err(said)?;
    let metadata = metadata(copied)
        .attach(None)
        .ok_or_else(|| "the gold catalog has no attach string".to_owned())?;
    attach(connection.as_mut(), metadata, &gold).map_err(said)?;
    Ok(connection)
}

/// Attaches the catalog `metadata` with the data path of `gold` in the copy: the catalog
/// keeps the one the data had where it was copied from.
fn attach(
    connection: &mut dyn DatabaseConnection,
    metadata: String,
    gold: &ZoneStorage,
) -> Result<(), PortError> {
    let mut data_path = gold.data_path.clone();
    if !data_path.ends_with('/') {
        data_path.push('/');
    }
    // The alias is `GOLD`.
    let sql = "ATTACH ? AS gold (DATA_PATH ?, OVERRIDE_DATA_PATH true)";
    let params = [SqlValue::Text(metadata), SqlValue::Text(data_path)];
    connection.execute(sql, &params).map(|_| ())
}

/// Loads `extension` when the cache holds it; nothing is ever downloaded (MG-REQ-1551.7).
fn load_cached(
    connection: &mut dyn DatabaseConnection,
    extension: Extension,
) -> Result<(), Unread> {
    let name = extension.name();
    let installed = connection
        .query_arrow(
            "SELECT 1 FROM duckdb_extensions() WHERE extension_name = ? AND installed",
            &[SqlValue::Text(name.to_owned())],
        )
        .map_err(|error| error.to_string())?;
    if installed.iter().all(|batch| batch.num_rows() == 0) {
        return Err(Unread {
            reason: format!("the DuckDB extension `{name}` is not in the cache"),
            cache: true,
        });
    }
    connection
        .load_extension(extension)
        .map_err(|error| error.to_string().into())
}

/// Copies the database file `path`, with the file of its latest changes when it has one, into
/// `directory`, and returns the path of the copy.
///
/// # Errors
///
/// Fails when a file cannot be read or written.
pub(super) fn duplicate(
    files: &dyn FileSystem,
    path: &Path,
    directory: &Path,
) -> Result<PathBuf, PortError> {
    files.create_dir_all(directory)?;
    let copy = directory.join(path.file_name().unwrap_or_default());
    copy_file(files, path, &copy)?;
    for suffix in BESIDE {
        let beside = with_suffix(path, suffix);
        if files.exists(&beside)? {
            copy_file(files, &beside, &with_suffix(&copy, suffix))?;
        }
    }
    Ok(copy)
}

/// Copies the file `from`, of any size, to `to`.
fn copy_file(files: &dyn FileSystem, from: &Path, to: &Path) -> Result<(), PortError> {
    let (mut read, mut write) = (files.open(from)?, files.create(to)?);
    std::io::copy(&mut read, &mut write)
        .and_then(|_| write.flush())
        .map_err(|error| {
            PortError::Failed(format!("`{}` cannot be copied: {error}", from.display()))
        })
}

/// `path` with `suffix` after its whole name.
fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

fn shown(path: &Path) -> String {
    path.display().to_string()
}
