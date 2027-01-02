//! Tests of the encryption of the data files of a store (MG-REQ-0543) on the real DuckDB. They
//! return at once when an extension is not cached and cannot be downloaded, except in CI (`CI`
//! set), where that fails them.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow::array::{ArrayRef, Int64Array, RecordBatch, StringArray};
use arrow::datatypes::{DataType, Field, Schema};
use mergus_adapter::StorageAdapter;
use mergus_load::{RawError, RawLoad, SqlCatalog, Watermarks, load_raw, open_store};
use mergus_ports::real::{RealClock, RealDatabase, RealEnvironment, RealFileSystem};
use mergus_ports::{
    Database, DatabaseLocation, DuckLakeCatalog, Environment, FileSystem, SqlText, Timestamp, sql,
};
use mergus_source::DeclaredTable;

use crate::raw::on_disk::{clock, extension_unavailable};

/// A text that must never appear in an encrypted data file.
const SENTINEL: &str = "mergus-plaintext-sentinel";

/// The store at `dir`, encrypted or not.
#[cfg(test)]
pub(crate) fn store(dir: &Path, encrypted: bool) -> SqlCatalog {
    let file = dir.join("catalog.sqlite").display().to_string();
    SqlCatalog {
        catalog: DuckLakeCatalog {
            alias: "store".to_owned(),
            metadata: format!("sqlite:{file}"),
            data_path: format!("{}/", dir.join("data").display()),
            encrypted,
            writer: None,
        },
        name: file,
        snapshot: None,
    }
}

/// Loads two notes into the store at `dir`, one after the other.
#[cfg(test)]
pub(crate) fn loaded(database: &RealDatabase, dir: &Path, encrypted: bool) -> Result<(), RawError> {
    let mut adapter = open_store(database, &RealFileSystem, &store(dir, encrypted), clock())?;
    let (time, marks) = (RealClock::new(), Watermarks::default());
    let first = load_raw((&mut adapter, None), &time, &notes(1), None, &marks).unwrap();
    // The second load reads the current rows back from the files.
    let second = load_raw((&mut adapter, None), &time, &notes(2), Some(&first), &marks);
    let current: usize = adapter
        .read_at("raw.notes", &second.unwrap())
        .unwrap()
        .map(|batch| batch.unwrap().num_rows())
        .sum();
    assert_eq!(current, 2);
    Ok(())
}

/// MG-REQ-0543.1 and MG-REQ-0543.3: the data files of an encrypted store hold no plaintext and
/// its catalog keeps a key for each; those of another store are plain Parquet; and a store is
/// not opened as what it is not.
#[test]
fn mg_req_0543_data_files_are_encrypted_when_the_company_says_so() {
    let in_ci = RealEnvironment.var("CI").is_some();
    let Some(cache) = RealEnvironment.cache_dir() else {
        assert!(!in_ci, "no user cache directory in CI");
        return;
    };
    let database = RealDatabase::new(&cache);
    for encrypted in [true, false] {
        let dir = crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), "mergus-encryption");
        match loaded(&database, &dir, encrypted) {
            Ok(()) => {}
            Err(error) if extension_unavailable(&error) => {
                assert!(!in_ci, "an extension is unavailable in CI: {error}");
                return;
            }
            Err(error) => panic!("{error}"),
        }
        let written = files(&dir.join("data"));
        assert!(!written.is_empty());
        let hidden = |path: &PathBuf| {
            let bytes = RealFileSystem.read(path).unwrap();
            let text = SENTINEL.as_bytes();
            !bytes.windows(text.len()).any(|window| window == text)
        };
        assert_eq!(written.iter().all(hidden), encrypted, "{written:?}");
        keys(&database, &dir, encrypted);
        let other = open_store(
            &database,
            &RealFileSystem,
            &store(&dir, !encrypted),
            clock(),
        );
        assert_eq!(other.err().unwrap().code(), Some("MG-0512"));
    }
}

/// The catalog at `dir` keeps a key for every data file, or for none.
#[cfg(test)]
fn keys(database: &RealDatabase, dir: &Path, encrypted: bool) {
    let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
    connection
        .load_extension(mergus_ports::Extension::Sqlite)
        .unwrap();
    let file = dir.join("catalog.sqlite").display().to_string();
    let attach = sql!("ATTACH ? AS metadata (TYPE sqlite, READ_ONLY)");
    connection
        .execute(&attach, &[mergus_ports::SqlValue::Text(file)])
        .unwrap();
    let keyed = sql!(
        "SELECT count(*) AS files FROM metadata.ducklake_data_file \
         WHERE encryption_key IS NOT NULL AND encryption_key <> ''"
    );
    let every = sql!("SELECT count(*) AS files FROM metadata.ducklake_data_file");
    let every = count(connection.as_mut(), &every);
    // Every write of each table is a file of its own, and none is in the catalog.
    assert!(every >= 4, "{every}");
    let expected = if encrypted { every } else { 0 };
    assert_eq!(count(connection.as_mut(), &keyed), expected);
}

#[cfg(test)]
/// Load `load` of `notes`, keyed by `id`: the note `load`, holding [`SENTINEL`].
fn notes(load: i64) -> RawLoad {
    let schema = Arc::new(Schema::new(vec![
        Field::new("id", DataType::Int64, false),
        Field::new("text", DataType::Utf8, false),
    ]));
    let ids: ArrayRef = Arc::new(Int64Array::from(vec![load]));
    let texts: ArrayRef = Arc::new(StringArray::from(vec![SENTINEL]));
    RawLoad {
        source: "app".to_owned(),
        table: DeclaredTable {
            name: "notes".to_owned(),
            raw_name: "notes".to_owned(),
            key: vec!["id".to_owned()],
            incremental: None,
        },
        load_id: format!("load-{load}"),
        extracted_at: Timestamp::from_unix_nanos(0),
        rows: vec![RecordBatch::try_new(Arc::clone(&schema), vec![ids, texts]).unwrap()],
        schema,
        deleted: Vec::new(),
    }
}

#[cfg(test)]
/// The paths of every file under `dir`.
fn files(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in RealFileSystem.list_dir(dir).unwrap() {
        match RealFileSystem.list_dir(&entry) {
            Ok(_) => found.extend(files(&entry)),
            Err(_) => found.push(entry),
        }
    }
    found
}

#[cfg(test)]
/// The one `BIGINT` that `sql` returns.
fn count(connection: &mut dyn mergus_ports::DatabaseConnection, sql: &SqlText) -> i64 {
    use arrow::array::AsArray;
    let batches = connection.query_arrow(sql, &[]).unwrap();
    batches[0]
        .column(0)
        .as_primitive::<arrow::datatypes::Int64Type>()
        .value(0)
}
