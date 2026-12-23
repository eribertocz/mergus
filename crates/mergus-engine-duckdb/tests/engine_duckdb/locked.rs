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
use mergus_ports::{
    CancelToken, Database, DatabaseLocation, FileSystem, Random, SqlText, SqlValue, sql,
};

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
        sql: SqlText::external(sql),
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

/// Fails `sql`, with `params` bound, after `macros`, and checks the failure is `MG-0103`,
/// naming `orders` and `kind`, quoting nothing of DuckDB's text nor `hidden`.
#[cfg(test)]
fn refused(
    database: &dyn Database,
    dir: &Path,
    (sql, params): (&str, Vec<SqlValue>),
    macros: &[&str],
    (kind, hidden): (&str, &str),
) {
    let mut segment = segment(dir, sql, macros, Vec::new(), ids());
    segment.params = params;
    let error = run(database, &segment).unwrap_err();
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
    let macros = ["CREATE MACRO same(a) AS a;"];
    let sql = "SELECT same(id) AS id FROM staged";
    run(database, &segment(dir, sql, &macros, vec![input], ids())).unwrap();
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
    run(database, &segment(dir, sql, &[], Vec::new(), temp)).unwrap();
    let batches = taken(dir);
    let own = batches[0].column(0).as_string::<i32>().value(0).to_owned();
    assert_eq!(Path::new(&own).parent(), Some(spill));
}

/// Anything else a project text asks for is refused, in the model's SQL or in a macro.
#[cfg(test)]
fn refuses_the_rest(database: &dyn Database, dir: &Path) {
    let read = "SELECT id FROM read_parquet(?)";
    let other = path(&dir.join("other.parquet"));
    refused(
        database,
        dir,
        (read, vec![other]),
        &[],
        ("a file", "other.parquet"),
    );
    let url = SqlValue::Text("https://example.com/orders.parquet".to_owned());
    refused(
        database,
        dir,
        (read, vec![url]),
        &[],
        ("a URL", "example.com"),
    );
    let one = ("SELECT 1::BIGINT AS id", Vec::new());
    let attach = ["ATTACH '/nonexistent/other.duckdb' AS other;"];
    refused(
        database,
        dir,
        one.clone(),
        &attach,
        ("a file", "other.duckdb"),
    );
    let set = ["SET enable_external_access = true;"];
    refused(
        database,
        dir,
        one.clone(),
        &set,
        ("a setting", "enable_external"),
    );
    let install = ["INSTALL json;"];
    refused(database, dir, one, &install, ("an extension", "json"));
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
