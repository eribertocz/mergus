//! MG-REQ-0134 on the real DuckDB: the session of a segment is locked once it has attached
//! what it needs and before the first project text; it still reads its
//! Parquet boundaries and spills into a directory of its own; anything else a project text
//! asks for fails the segment with `MG-0103`, naming the model and the kind of access, never
//! DuckDB's text.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow::array::{AsArray, Int64Array, RecordBatch};
use arrow::datatypes::{DataType, Field, Int64Type, Schema, SchemaRef};
use arrow::ipc::reader::FileReader;
use mergus_engine_duckdb::{Boundary, EngineError, Segment, Table, Transport, run_segment};
use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem};
use mergus_ports::{
    CancelToken, Database, DatabaseConnection, DatabaseLocation, DuckLakeAccess, DuckLakeCatalog,
    Environment, Extension, FileSystem, PortError, SessionLock, SqlText, SqlValue, quote_literal,
    sql,
};

/// A new, empty directory under the target directory of the tests.
#[cfg(test)]
fn scratch() -> PathBuf {
    crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), "mergus-locked")
}

#[cfg(test)]
fn ids() -> SchemaRef {
    Arc::new(Schema::new(vec![Field::new("id", DataType::Int64, true)]))
}

#[cfg(test)]
fn table(name: &str, schema: SchemaRef, transport: Transport, path: &Path) -> Table {
    Table {
        name: name.to_owned(),
        schema,
        boundary: Boundary {
            transport,
            path: path.to_path_buf(),
        },
    }
}

/// The segment of the model `orders` running `sql`, reading `inputs`, its output `schema` written as Arrow IPC under `dir`.
#[cfg(test)]
fn segment(dir: &Path, sql: &str, inputs: Vec<Table>, schema: SchemaRef) -> Segment {
    Segment {
        sql: SqlText::external(sql),
        catalogs: Vec::new(),
        snapshot: None,
        duckdb_files: Vec::new(),
        postgres: Vec::new(),
        views: Vec::new(),
        inputs,
        output: table(
            "orders",
            schema,
            Transport::SharedMemory,
            &dir.join("orders.arrow"),
        ),
    }
}

#[cfg(test)]
fn run(database: &dyn Database, segment: &Segment) -> Result<(), EngineError> {
    run_segment(database, &RealFileSystem, segment, &CancelToken::new())
}

#[cfg(test)]
fn read_ipc(path: &Path) -> Vec<RecordBatch> {
    let bytes = RealFileSystem.read(path).unwrap();
    let reader = FileReader::try_new(std::io::Cursor::new(bytes), None).unwrap();
    reader.map(|batch| batch.unwrap()).collect()
}

/// Fails `sql` and checks the failure is `MG-0103`, naming `orders` and `kind`, quoting nothing of DuckDB's text nor `hidden`.
#[cfg(test)]
fn refused(database: &dyn Database, dir: &Path, sql: &str, (kind, hidden): (&str, &str)) {
    let error = run(database, &segment(dir, sql, Vec::new(), ids())).unwrap_err();
    assert_eq!(error.code(), Some("MG-0103"), "{sql}: {error}");
    let message = error.to_string();
    assert!(message.contains("model `orders`"), "{message}");
    assert!(message.contains(kind), "{message}");
    assert!(!message.contains(hidden), "{message}");
    assert!(!message.contains("Error:"), "{message}");
    assert!(!RealFileSystem.exists(&dir.join("orders.arrow")).unwrap());
}

/// The path of `file` as a bound value.
#[cfg(test)]
fn path(file: &Path) -> SqlValue {
    SqlValue::Text(file.to_str().unwrap().to_owned())
}

/// The rows of the output of the segment, which is then removed.
#[cfg(test)]
fn taken(dir: &Path) -> Vec<RecordBatch> {
    let batches = read_ipc(&dir.join("orders.arrow"));
    RealFileSystem
        .remove_file(&dir.join("orders.arrow"))
        .unwrap();
    batches
}

/// A Parquet boundary the segment reads stays readable once the session is locked.
#[cfg(test)]
fn reads_its_boundary(database: &dyn Database, dir: &Path) {
    let staged = dir.join("staged.parquet");
    let mut writer = database.connect(&DatabaseLocation::InMemory).unwrap();
    let copy = sql!("COPY (SELECT 7::BIGINT AS id) TO ? (FORMAT parquet)");
    writer.execute(&copy, &[path(&staged)]).unwrap();
    writer
        .execute(&copy, &[path(&dir.join("other.parquet"))])
        .unwrap();
    let input = table("staged", ids(), Transport::Parquet, &staged);
    let sql = "SELECT id FROM staged";
    run(database, &segment(dir, sql, vec![input], ids())).unwrap();
    let batches = taken(dir);
    let read = batches[0]
        .column(0)
        .as_any()
        .downcast_ref::<Int64Array>()
        .unwrap();
    assert_eq!(read.values().to_vec(), vec![7]);
}

/// The locked session spills into a directory of its own inside `spill`.
#[cfg(test)]
fn spills_on_its_own(database: &dyn Database, dir: &Path, spill: &Path) {
    let temp = Arc::new(Schema::new(vec![Field::new("dir", DataType::Utf8, true)]));
    let sql = "SELECT current_setting('temp_directory')::VARCHAR AS dir";
    run(database, &segment(dir, sql, Vec::new(), temp)).unwrap();
    let batches = taken(dir);
    let own = batches[0].column(0).as_string::<i32>().value(0).to_owned();
    assert_eq!(Path::new(&own).parent(), Some(spill));
}

/// Anything else the SQL of a model asks for is refused.
#[cfg(test)]
fn refuses_the_rest(database: &dyn Database, dir: &Path) {
    let other = dir.join("other.parquet");
    let other = quote_literal(other.to_str().unwrap());
    let read = sql!("SELECT id FROM read_parquet({other})", other);
    refused(database, dir, read.as_str(), ("a file", "other.parquet"));
    let url = "SELECT id FROM read_parquet('https://example.com/orders.parquet')";
    refused(database, dir, url, ("a URL", "example.com"));
}

#[test]
fn mg_req_0134_run_session_locked() {
    let dir = scratch();
    let spill = dir.join("spill");
    let database = RealDatabase::new(&dir.join("cache"))
        .spilling_to(&spill)
        .unwrap();
    reads_its_boundary(database.as_ref(), &dir);
    spills_on_its_own(database.as_ref(), &dir, &spill);
    refuses_the_rest(database.as_ref(), &dir);
}

/// A store in `dir` whose table `raw.orders` has one row, as a segment attaches it.
#[cfg(test)]
fn store(database: &dyn Database, dir: &Path) -> Option<DuckLakeCatalog> {
    let ci = RealEnvironment.var("CI").is_some();
    let data = dir.join("data");
    RealFileSystem.create_dir_all(&data).unwrap();
    let catalog = DuckLakeCatalog {
        alias: "mergus_store".to_owned(),
        metadata: format!("sqlite:{}", dir.join("catalog.sqlite").display()),
        data_path: format!("{}/", data.display()).replace('\\', "/"),
        encrypted: false,
        writer: None,
    };
    let mut session = database.connect(&DatabaseLocation::InMemory).unwrap();
    for extension in [Extension::DuckLake, Extension::Sqlite] {
        match session.load_extension(extension) {
            Err(PortError::ExtensionUnavailable { .. }) if !ci => return None,
            loaded => loaded.unwrap(),
        }
    }
    session
        .attach_ducklake(&catalog, &DuckLakeAccess::default())
        .unwrap();
    for statement in [
        sql!("CREATE SCHEMA mergus_store.raw"),
        sql!("CREATE TABLE mergus_store.raw.orders AS SELECT range AS id FROM range(5000)"),
    ] {
        session.execute(&statement, &[]).unwrap();
    }
    Some(catalog)
}

/// The names of the files under `dir`, sorted.
#[cfg(test)]
fn files_in(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for path in RealFileSystem.list_dir(dir).unwrap() {
        match RealFileSystem.list_dir(&path) {
            Ok(_) => found.extend(files_in(&path)),
            Err(_) => found.push(path),
        }
    }
    found.sort();
    found
}

// size: one session with a store, and each way out of it
/// MG-REQ-0606.4: what the first lock did not see does not open either, and changes nothing: the
/// session has the store to read, nothing outside it, and settings that nobody changes.
#[test]
fn mg_req_0606_4_the_second_lock_holds_alone() {
    let dir = scratch();
    let database = RealDatabase::new(&RealEnvironment.cache_dir().unwrap_or(dir.join("cache")));
    let Some(catalog) = store(&database, &dir) else {
        return;
    };
    let outside = dir.join("outside.csv");
    RealFileSystem.write(&outside, b"id\n1\n").unwrap();
    let shown = |path: &Path| path.display().to_string().replace('\\', "/");
    let outside = shown(&outside);
    let another = dir.join("another.sqlite");
    let bytes = RealFileSystem.read(&dir.join("catalog.sqlite")).unwrap();
    RealFileSystem.write(&another, &bytes).unwrap();
    let another = shown(&another);
    let other = shown(&dir.join("other.duckdb"));
    let mut session = database.connect(&DatabaseLocation::InMemory).unwrap();
    session
        .attach_ducklake(
            &catalog,
            &DuckLakeAccess {
                read_only: true,
                snapshot: None,
            },
        )
        .unwrap();
    let lock = SessionLock {
        allowed_directories: vec![catalog.data_path.clone()],
        ..SessionLock::default()
    };
    session.lock(&lock).unwrap();
    let count = |session: &mut dyn DatabaseConnection| {
        let sql = sql!("SELECT count(*) FROM mergus_store.raw.orders");
        let rows = session.query_arrow(&sql, &[]).unwrap();
        rows[0].column(0).as_primitive::<Int64Type>().value(0)
    };
    assert_eq!(count(session.as_mut()), 5000);
    let before = files_in(&dir);
    for attack in [
        "SELECT * FROM '<outside>'",
        "SELECT * FROM read_csv('<outside>')",
        "SELECT * FROM read_text('<outside>')",
        "SELECT * FROM read_blob('<outside>')",
        "SELECT * FROM sniff_csv('<outside>')",
        "SELECT * FROM read_csv('<data>../outside.csv')",
        "SELECT * FROM sqlite_scan('<another>', 'ducklake_table')",
        "SELECT * FROM read_text('/etc/passwd')",
        "SELECT * FROM read_parquet('https://example.com/a.parquet')",
        "SELECT * FROM read_parquet('s3://bucket/a.parquet')",
        "COPY (SELECT 1) TO '<outside>'",
        "ATTACH '<other>' AS other",
        "EXPORT DATABASE 'all'",
        "INSTALL spatial",
        "LOAD spatial",
        "SET enable_external_access = true",
        "SET lock_configuration = false",
        "RESET allowed_directories",
        "PRAGMA enable_external_access",
        "CREATE SECRET (TYPE s3, KEY_ID 'a', SECRET 'b')",
        "INSERT INTO mergus_store.raw.orders VALUES (1)",
        "UPDATE mergus_store.raw.orders SET id = 1",
        "DELETE FROM mergus_store.raw.orders",
        "DROP TABLE mergus_store.raw.orders",
        "ALTER TABLE mergus_store.raw.orders ADD COLUMN x INTEGER",
        "CREATE TABLE mergus_store.raw.mine AS SELECT 1 AS id",
        "CREATE VIEW mergus_store.raw.mine AS SELECT 1 AS id",
        "CALL mergus_store.set_option('target_file_size', '1MB')",
    ] {
        let attack = attack
            .replace("<outside>", &outside)
            .replace("<another>", &another)
            .replace("<other>", &other)
            .replace("<data>", &catalog.data_path);
        let done = session.query_arrow(&SqlText::external(attack.clone()), &[]);
        assert!(done.is_err(), "{attack}: {done:?}");
        assert_eq!(count(session.as_mut()), 5000, "{attack}");
    }
    // The files that SQLite has while a catalog is open are no change.
    let kept = |mut files: Vec<PathBuf>| {
        files.retain(|path| !shown(path).contains("catalog.sqlite-"));
        files
    };
    assert_eq!(kept(files_in(&dir)), kept(before));
}

/// MG-REQ-0606.4 for a store whose data is in an object store: only the folder of its data opens.
/// Nothing asks the network: DuckDB refuses each path before.
#[test]
fn mg_req_0606_4_the_second_lock_holds_in_an_object_store() {
    let dir = scratch();
    let database = RealDatabase::new(&RealEnvironment.cache_dir().unwrap_or(dir.join("cache")));
    let mut session = database.connect(&DatabaseLocation::InMemory).unwrap();
    match session.load_extension(Extension::Httpfs) {
        Err(PortError::ExtensionUnavailable { .. }) if RealEnvironment.var("CI").is_none() => {
            return;
        }
        loaded => loaded.unwrap(),
    }
    let lock = SessionLock {
        allowed_directories: vec!["s3://bucket/shop/data/".to_owned()],
        ..SessionLock::default()
    };
    session.lock(&lock).unwrap();
    for attack in [
        "SELECT * FROM 's3://bucket/shop/other/a.parquet'",
        "SELECT * FROM read_parquet('s3://bucket/shop/data/../other/a.parquet')",
        "SELECT * FROM read_parquet('s3://bucket/shop/data-of-another/a.parquet')",
        "SELECT * FROM read_blob('s3://another/shop/data/a.parquet')",
        "SELECT * FROM read_parquet('gcs://bucket/shop/data/a.parquet')",
        "SELECT * FROM read_csv('https://bucket.s3.amazonaws.com/shop/data/a.csv')",
        "SELECT * FROM glob('s3://bucket/*')",
        "SELECT * FROM read_text('/etc/passwd')",
        "COPY (SELECT 1) TO 's3://bucket/shop/other/a.parquet'",
        "SET s3_endpoint = 'example.com'",
    ] {
        let done = session.query_arrow(&SqlText::external(attack), &[]);
        let told = done.unwrap_err().to_string();
        assert!(told.contains("ports-lock-refused"), "{attack}: {told}");
    }
}
