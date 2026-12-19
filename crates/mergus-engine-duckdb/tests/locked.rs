//! MG-REQ-0134 on the real DuckDB: the session of a segment is locked once it has attached
//! what it needs and before the first project text, macros included; it still reads its
//! Parquet boundaries and spills into a directory of its own; anything else a project text
//! asks for fails the segment with `MG-0103`, naming the model and the kind of access, never
//! DuckDB's text.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow::array::{AsArray, Int64Array, RecordBatch};
use arrow::datatypes::{DataType, Field, Schema, SchemaRef};
use arrow::ipc::reader::FileReader;
use mergus_engine_duckdb::{Boundary, EngineError, Segment, Table, Transport, run_segment};
use mergus_ports::real::{RealDatabase, RealFileSystem, RealRandom};
use mergus_ports::{CancelToken, Database, DatabaseLocation, FileSystem, Random, SqlValue};

/// A new, empty directory under the target directory of the tests.
#[cfg(test)]
fn scratch() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "mergus-locked-{:016x}",
        RealRandom::new().next_u64()
    ));
    RealFileSystem.create_dir_all(&dir).unwrap();
    dir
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

/// The segment of the model `orders` running `sql` after `macros`, reading `inputs`, its
/// output `schema` written as Arrow IPC under `dir`.
#[cfg(test)]
fn segment(
    dir: &Path,
    sql: &str,
    macros: &[&str],
    inputs: Vec<Table>,
    schema: SchemaRef,
) -> Segment {
    Segment {
        sql: sql.to_owned(),
        params: Vec::new(),
        macros: macros.iter().map(|text| (*text).to_owned()).collect(),
        catalogs: Vec::new(),
        snapshot: None,
        duckdb_files: Vec::new(),
        postgres: Vec::new(),
        in_place: Vec::new(),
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

/// Fails `sql` after `macros` and checks the failure is `MG-0103`, naming `orders` and
/// `kind`, quoting nothing of DuckDB's text nor `hidden`.
#[cfg(test)]
fn refused(
    database: &dyn Database,
    dir: &Path,
    sql: &str,
    macros: &[&str],
    kind: &str,
    hidden: &str,
) {
    let error = run(database, &segment(dir, sql, macros, Vec::new(), ids())).unwrap_err();
    assert_eq!(error.code(), Some("MG-0103"), "{sql}: {error}");
    let message = error.to_string();
    assert!(message.contains("model `orders`"), "{message}");
    assert!(message.contains(kind), "{message}");
    assert!(!message.contains(hidden), "{message}");
    assert!(!message.contains("Error:"), "{message}");
    assert!(!RealFileSystem.exists(&dir.join("orders.arrow")).unwrap());
}

#[test]
fn mg_req_0134_run_session_locked() {
    let dir = scratch();
    let spill = dir.join("spill");
    let database = RealDatabase::new(&dir.join("cache"))
        .spilling_to(&spill)
        .unwrap();
    let database = database.as_ref();

    // A Parquet boundary the segment reads stays readable.
    let staged = dir.join("staged.parquet");
    let mut writer = database.connect(&DatabaseLocation::InMemory).unwrap();
    let path = |file: &Path| SqlValue::Text(file.to_str().unwrap().to_owned());
    let copy = "COPY (SELECT 7::BIGINT AS id) TO ? (FORMAT parquet)";
    writer.execute(copy, &[path(&staged)]).unwrap();
    let other = dir.join("other.parquet");
    writer.execute(copy, &[path(&other)]).unwrap();
    let input = table("staged", ids(), Transport::Parquet, &staged);
    let macros = ["CREATE MACRO same(a) AS a;"];
    let sql = "SELECT same(id) AS id FROM staged";
    run(database, &segment(&dir, sql, &macros, vec![input], ids())).unwrap();
    let batches = read_ipc(&dir.join("orders.arrow"));
    let read = batches[0]
        .column(0)
        .as_any()
        .downcast_ref::<Int64Array>()
        .unwrap();
    assert_eq!(read.values().to_vec(), vec![7]);
    RealFileSystem
        .remove_file(&dir.join("orders.arrow"))
        .unwrap();

    // It spills into a directory of its own inside the spill directory.
    let temp = Arc::new(Schema::new(vec![Field::new("dir", DataType::Utf8, true)]));
    let sql = "SELECT current_setting('temp_directory')::VARCHAR AS dir";
    run(database, &segment(&dir, sql, &[], Vec::new(), temp)).unwrap();
    let batches = read_ipc(&dir.join("orders.arrow"));
    let own = batches[0].column(0).as_string::<i32>().value(0).to_owned();
    assert_eq!(Path::new(&own).parent(), Some(spill.as_path()));
    RealFileSystem
        .remove_file(&dir.join("orders.arrow"))
        .unwrap();

    // Anything else a project text asks for is refused: in the model's SQL...
    let other = other.to_str().unwrap();
    let file = format!("SELECT id FROM read_parquet('{other}')");
    refused(database, &dir, &file, &[], "a file", other);
    let url = "SELECT id FROM read_parquet('https://example.com/orders.parquet')";
    refused(database, &dir, url, &[], "a URL", "example.com");
    // ... and in a macro, which runs after the lock.
    let attach = format!("ATTACH '{}' AS other;", dir.join("other.duckdb").display());
    refused(
        database,
        &dir,
        "SELECT 1::BIGINT AS id",
        &[&attach],
        "a file",
        "other.duckdb",
    );
    let set = ["SET enable_external_access = true;"];
    refused(
        database,
        &dir,
        "SELECT 1::BIGINT AS id",
        &set,
        "a setting",
        "enable_external",
    );
    let install = ["INSTALL json;"];
    refused(
        database,
        &dir,
        "SELECT 1::BIGINT AS id",
        &install,
        "an extension",
        "json",
    );
}
