//! The tables the current manifests of a copy pin, read at their pinned versions
//! (MG-REQ-1551.3) through DuckDB, whose extension is loaded only from the cache
//! (MG-REQ-1551.7).

use std::io::Write as _;
use std::path::{Path, PathBuf};

use mergus_adapter_ducklake::{Catalog, Zone, ZoneStorage, zone_storage};
use mergus_contracts::generated::mergus_manifest_v1::{MergusManifest, PinKind, Table};
use mergus_contracts::{Diagnostic, Text, text};
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, Extension, FileSystem, PortError, SqlValue,
    message, quote_qualified, sql,
};
use mergus_project::Configuration;

use crate::UpkeepPorts;

/// The code of a table version that cannot be read (MG-REQ-1551.4).
const UNREADABLE: &str = "MG-1503";

/// The name the gold catalog is attached as.
const GOLD: &str = "gold";

/// Why the catalog of a copy cannot be read.
struct Unread {
    reason: Text,
    /// Whether it is the cache that lacks something, and not the copy.
    cache: bool,
}

impl From<Text> for Unread {
    fn from(reason: Text) -> Self {
        Self {
            reason,
            cache: false,
        }
    }
}

/// The files DuckDB or SQLite keep beside a database, with changes that belong to it.
const BESIDE: [&str; 2] = [".wal", "-wal"];

/// The finding of each table that `manifest`, the current one of an environment whose
/// configuration is `seen`, pins at a version the copy cannot read.
pub(crate) fn unreadable(
    ports: UpkeepPorts<'_>,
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
    let encrypted = pinned.iter().any(|(table, _)| table.encrypted);
    match attached(ports, seen, encrypted, &scratch.join(&manifest.manifest_id)) {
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
                if unread.cache {
                    // Some command reads the gold: it fetches the extension.
                    found.hint = Some(text!("upkeep-fetch-extension"));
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
) -> Result<(), Text> {
    let version: i64 = snapshot
        .parse()
        .map_err(|_| text!("upkeep-not-a-snapshot", snapshot))?;
    let table = quote_qualified(&[GOLD, physical]);
    let sql = sql!("SELECT * FROM {table} AT (VERSION => ?)", table);
    connection
        .query_arrow_each(&sql, &[SqlValue::Integer(version)], &mut |_| Ok(()))
        .map_err(|error| error.text())
}

/// A connection where the gold catalog of `seen` is attached, from a copy of its file in
/// `scratch`: attaching a DuckLake catalog may write to it.
fn attached(
    ports: UpkeepPorts<'_>,
    seen: &Configuration,
    encrypted: bool,
    scratch: &Path,
) -> Result<Box<dyn DatabaseConnection>, Unread> {
    let gold = zone_storage(seen)
        .into_iter()
        .find(|storage| storage.zone == Zone::Gold)
        .ok_or_else(|| text!("upkeep-no-gold"))?;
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
            return Err(text!("upkeep-no-catalog").into());
        }
    };
    let copied = duplicate(ports.files, Path::new(file), scratch).map_err(said)?;
    let metadata = metadata(copied)
        .attach(None)
        .ok_or_else(|| text!("upkeep-no-attach-string"))?;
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
    let sql = sql!("ATTACH ? AS gold (DATA_PATH ?, OVERRIDE_DATA_PATH true)");
    let params = [SqlValue::Text(metadata), SqlValue::Text(data_path)];
    connection.execute(&sql, &params).map(|_| ())
}

/// Loads `extension` when the cache holds it; nothing is ever downloaded (MG-REQ-1551.7).
fn load_cached(
    connection: &mut dyn DatabaseConnection,
    extension: Extension,
) -> Result<(), Unread> {
    let name = extension.name();
    let installed = connection
        .query_arrow(
            &sql!("SELECT 1 FROM duckdb_extensions() WHERE extension_name = ? AND installed"),
            &[SqlValue::Text(name.to_owned())],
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
            PortError::Failed(message!("upkeep-not-copied", path = from.display(), error))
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
