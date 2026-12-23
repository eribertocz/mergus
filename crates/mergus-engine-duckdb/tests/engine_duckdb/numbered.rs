//! MG-REQ-0639 on the real DuckDB: a step whose result holds names DuckDB cannot tell apart
//! stores its columns under the numbered names its declared output gives, in output order.

#![cfg(test)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow::array::{AsArray, RecordBatch};
use arrow::datatypes::{DataType, Field, Int32Type, Schema, SchemaRef};
use arrow::ipc::reader::FileReader;
use mergus_engine_duckdb::{Boundary, Segment, Table, Transport, run_segment};
use mergus_ports::real::{RealDatabase, RealFileSystem, RealRandom};
use mergus_ports::{CancelToken, FileSystem, Random, SqlText, SqlValue};

/// Returns a new, empty directory under the target directory of the tests.
fn scratch() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "mergus-engine-duckdb-numbered-{:016x}",
        RealRandom::new().next_u64()
    ));
    RealFileSystem.create_dir_all(&dir).unwrap();
    dir
}

/// A schema of `INTEGER` columns named `names`.
fn integers(names: &[&str]) -> SchemaRef {
    Arc::new(Schema::new(
        names
            .iter()
            .map(|name| Field::new(*name, DataType::Int32, true))
            .collect::<Vec<_>>(),
    ))
}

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

fn segment(sql: &str, params: Vec<SqlValue>, inputs: Vec<Table>, output: Table) -> Segment {
    Segment {
        sql: SqlText::external(sql),
        params,
        macros: Vec::new(),
        catalogs: Vec::new(),
        snapshot: None,
        duckdb_files: Vec::new(),
        postgres: Vec::new(),
        in_place: Vec::new(),
        inputs,
        output,
    }
}

fn run(dir: &Path, segment: &Segment) {
    run_segment(
        &RealDatabase::new(&dir.join("cache")),
        &RealFileSystem,
        segment,
        &CancelToken::new(),
    )
    .unwrap();
}

/// The column names and the first row of the Arrow IPC file `path`.
fn read_ipc(path: &Path) -> (Vec<String>, Vec<i32>) {
    let bytes = RealFileSystem.read(path).unwrap();
    let reader = FileReader::try_new(std::io::Cursor::new(bytes), None).unwrap();
    let names = reader
        .schema()
        .fields()
        .iter()
        .map(|field| field.name().clone())
        .collect();
    let batches: Vec<RecordBatch> = reader.map(|batch| batch.unwrap()).collect();
    let row = batches[0]
        .columns()
        .iter()
        .map(|column| column.as_primitive::<Int32Type>().value(0))
        .collect();
    (names, row)
}

/// The SQL of a step that gives `nombre`, `Nombre`, `id` and `id`, with a bound value and a
/// trailing comment and semicolon.
const CLASHING: &str = "SELECT 1 AS nombre, 2 AS \"Nombre\", ?::INTEGER AS id, 4 AS id; -- four";

const STORED: [&str; 4] = ["nombre", "Nombre_1", "id", "id_1"];

#[test]
fn mg_req_0639_duckdb_stores_clashing_columns_under_numbered_names() {
    let dir = scratch();
    let first = dir.join("first.arrow");
    let output = table("people", integers(&STORED), Transport::SharedMemory, &first);
    let params = vec![SqlValue::Integer(3)];
    run(&dir, &segment(CLASHING, params.clone(), Vec::new(), output));
    assert_eq!(read_ipc(&first), (owned(&STORED), vec![1, 2, 3, 4]));

    // A later step reads the numbered names.
    let later = dir.join("later.arrow");
    let input = table("people", integers(&STORED), Transport::SharedMemory, &first);
    let output = table(
        "later",
        integers(&["Nombre_1", "id_1"]),
        Transport::SharedMemory,
        &later,
    );
    let sql = "SELECT \"Nombre_1\", id_1 FROM people";
    run(&dir, &segment(sql, Vec::new(), vec![input], output));
    assert_eq!(read_ipc(&later), (owned(&["Nombre_1", "id_1"]), vec![2, 4]));

    // The same names through Parquet.
    let parquet = dir.join("people.parquet");
    let output = table("people", integers(&STORED), Transport::Parquet, &parquet);
    run(&dir, &segment(CLASHING, params, Vec::new(), output));
    let again = dir.join("again.arrow");
    let input = table("people", integers(&STORED), Transport::Parquet, &parquet);
    let output = table("again", integers(&STORED), Transport::SharedMemory, &again);
    let sql = "SELECT * FROM people";
    run(&dir, &segment(sql, Vec::new(), vec![input], output));
    assert_eq!(read_ipc(&again), (owned(&STORED), vec![1, 2, 3, 4]));
}

fn owned(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}
