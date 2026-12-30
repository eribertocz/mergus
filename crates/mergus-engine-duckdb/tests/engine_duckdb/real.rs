//! MG-REQ-0633, MG-REQ-0180 and MG-REQ-0604 on the real DuckDB and file system: the statements
//! the simulated tests record are the ones DuckDB runs. Parquet is built into the bundled
//! DuckDB, so no extension is needed.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow::array::{ArrayRef, Decimal128Array, Int64Array, TimestampMicrosecondArray};
use arrow::datatypes::{DataType, Field, Schema, SchemaRef, TimeUnit};
use arrow::ipc::reader::FileReader;
use arrow::ipc::writer::FileWriter;
use arrow::record_batch::RecordBatch;
use mergus_engine_duckdb::{Boundary, EngineError, Segment, Table, Transport, run_segment};
use mergus_ports::real::{RealDatabase, RealFileSystem};
use mergus_ports::{
    CancelToken, Database, DatabaseLocation, FileSystem, SqlText, SqlValue, quote_identifier, sql,
    types,
};

const MADRID: &str = "Europe/Madrid";

/// Returns a new, empty directory under the target directory of the tests.
#[cfg(test)]
pub fn scratch() -> PathBuf {
    crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), "mergus-engine-duckdb")
}

#[cfg(test)]
fn events_schema(id: DataType) -> SchemaRef {
    let zoned = DataType::Timestamp(TimeUnit::Microsecond, Some(MADRID.into()));
    Arc::new(Schema::new(vec![
        Field::new("id", id, true),
        Field::new("amount", DataType::Decimal128(14, 2), true),
        Field::new("at", zoned, true),
    ]))
}

#[cfg(test)]
fn events() -> RecordBatch {
    let amounts = Decimal128Array::from(vec![Some(123_456_789_012), None])
        .with_precision_and_scale(14, 2)
        .unwrap();
    let at = TimestampMicrosecondArray::from(vec![Some(1_700_000_000_000_000), None])
        .with_timezone(MADRID);
    let columns: Vec<ArrayRef> = vec![
        Arc::new(Int64Array::from(vec![1, 2])),
        Arc::new(amounts),
        Arc::new(at),
    ];
    RecordBatch::try_new(events_schema(DataType::Int64), columns).unwrap()
}

#[cfg(test)]
pub fn table(name: &str, schema: SchemaRef, transport: Transport, path: &Path) -> Table {
    let boundary = Boundary {
        transport,
        path: path.to_path_buf(),
    };
    Table {
        name: name.to_owned(),
        schema,
        boundary,
    }
}

#[cfg(test)]
pub fn segment(sql: &str, inputs: Vec<Table>, output: Table) -> Segment {
    Segment {
        sql: SqlText::external(sql),
        catalogs: Vec::new(),
        snapshot: None,
        duckdb_files: Vec::new(),
        postgres: Vec::new(),
        views: Vec::new(),
        inputs,
        output,
    }
}

#[cfg(test)]
pub fn read_ipc(path: &Path) -> (SchemaRef, Vec<RecordBatch>) {
    let bytes = RealFileSystem.read(path).unwrap();
    let reader = FileReader::try_new(std::io::Cursor::new(bytes), None).unwrap();
    let schema = reader.schema();
    (schema, reader.map(|batch| batch.unwrap()).collect())
}

/// The rows of the Arrow file `path`, however many batches it has.
#[cfg(test)]
fn whole(path: &Path) -> RecordBatch {
    let (schema, batches) = read_ipc(path);
    arrow::compute::concat_batches(&schema, &batches).unwrap()
}

/// Writes the events as Arrow IPC in a new scratch directory, then runs a segment that reads
/// them from shared memory and writes them as Parquet. Returns the directory and the Parquet
/// file.
#[cfg(test)]
fn staged() -> (PathBuf, PathBuf) {
    let dir = scratch();
    let source = dir.join("events.arrow");
    let mut bytes = Vec::new();
    let mut writer = FileWriter::try_new(&mut bytes, &events().schema()).unwrap();
    writer.write(&events()).unwrap();
    writer.finish().unwrap();
    drop(writer);
    RealFileSystem.write(&source, &bytes).unwrap();
    let schema = events_schema(DataType::Int64);
    let input = table("events", schema.clone(), Transport::SharedMemory, &source);
    let staged = dir.join("staged.parquet");
    let output = table("staged", schema, Transport::Parquet, &staged);
    let sql = "SELECT id * 2 // 2 AS id, amount, \"at\" FROM events";
    run(&dir, &segment(sql, vec![input], output)).unwrap();
    assert!(
        !RealFileSystem
            .exists(&dir.join("staged.parquet.duckdb"))
            .unwrap()
    );
    (dir, staged)
}

#[cfg(test)]
fn run(dir: &Path, segment: &Segment) -> Result<(), EngineError> {
    run_segment(
        &RealDatabase::new(&dir.join("cache")),
        &RealFileSystem,
        segment,
        &CancelToken::new(),
    )
}

#[test]
fn mg_req_0633_boundaries_round_trip_on_duckdb() {
    let (dir, staged) = staged();
    let schema = events_schema(DataType::Int64);
    let input = table("staged", schema.clone(), Transport::Parquet, &staged);
    let out = dir.join("out.arrow");
    let output = table("final", schema.clone(), Transport::SharedMemory, &out);
    let sql = "SELECT id, amount, \"at\" FROM staged ORDER BY id";
    run(&dir, &segment(sql, vec![input], output)).unwrap();
    let (read_schema, batches) = read_ipc(&out);
    assert_eq!(read_schema, schema);
    assert_eq!(batches, vec![events()]);
}

#[test]
fn mg_req_0633_empty_output_keeps_its_columns_on_duckdb() {
    let (dir, staged) = staged();
    let schema = events_schema(DataType::Int64);
    let input = table("staged", schema.clone(), Transport::Parquet, &staged);
    let empty = dir.join("empty.parquet");
    let output = table("empty", schema.clone(), Transport::Parquet, &empty);
    let none = "SELECT id, amount, \"at\" FROM staged WHERE id < 0";
    run(&dir, &segment(none, vec![input], output)).unwrap();
    let input = table("empty", schema.clone(), Transport::Parquet, &empty);
    let out = dir.join("empty.arrow");
    let output = table("final", schema.clone(), Transport::SharedMemory, &out);
    run(&dir, &segment("SELECT * FROM empty", vec![input], output)).unwrap();
    let (read_schema, batches) = read_ipc(&out);
    assert_eq!(read_schema, schema);
    assert!(batches.iter().all(|batch| batch.num_rows() == 0));
}

#[test]
fn mg_req_0180_parquet_input_of_another_type_fails_on_duckdb() {
    let (dir, staged) = staged();
    let input = table(
        "staged",
        events_schema(DataType::Int32),
        Transport::Parquet,
        &staged,
    );
    let out = dir.join("narrow.arrow");
    let output = table(
        "final",
        events_schema(DataType::Int64),
        Transport::SharedMemory,
        &out,
    );
    let sql = "SELECT id, amount, \"at\" FROM staged";
    let error = run(&dir, &segment(sql, vec![input], output)).unwrap_err();
    assert_eq!(error.code(), Some("MG-0101"), "{error}");
    assert!(matches!(&error, EngineError::Unrepresentable { column, .. } if column == "id"));
    assert!(!RealFileSystem.exists(&out).unwrap());
}

// size: one row per type, through each kind of file
/// Every type of Pauta goes from a segment to the next one, and is the same there.
#[test]
fn mg_req_0604_every_type_crosses_a_boundary_on_duckdb() {
    let dir = scratch();
    let values = [
        ("UUID", "'00000000-0000-0000-0000-0000000000ff'"),
        ("JSON", "json('{\"a\": [1, null]}')"),
        ("TIME", "TIME '13:45:00.000001'"),
        ("INTEGER[]", "[1, NULL, 3]"),
        ("JSON[]", "['1', 'null']"),
        ("UUID[]", "['00000000-0000-0000-0000-0000000000ff', NULL]"),
        (
            "STRUCT(\"id\" BIGINT, \"el año\" STRUCT(\"at\" TIMESTAMP WITH TIME ZONE))",
            "{'id': 1, 'el año': {'at': '2026-01-31 13:45:00+00'}}",
        ),
        (
            "MAP(VARCHAR, DECIMAL(18,2)[])",
            "MAP {'a': [1.25, NULL], 'b': NULL}",
        ),
    ];
    let mut fields = Vec::new();
    let (mut columns, mut nulls) = (Vec::new(), Vec::new());
    for (at, (data_type, value)) in values.iter().enumerate() {
        fields.push(types::field(&format!("c{at}"), data_type).unwrap());
        let [value, data_type] = [value, data_type].map(|text| SqlText::external(*text));
        nulls.push(sql!("CAST(NULL AS {data_type})", data_type));
        let name = quote_identifier(&format!("c{at}"));
        let column = sql!(
            "CAST({value} AS {data_type}) AS {name}",
            value,
            data_type,
            name
        );
        columns.push(column);
    }
    let schema = Arc::new(Schema::new(fields));
    let [columns, nulls] = [columns, nulls].map(|row| SqlText::join(row, &sql!(", ")));
    let sql = sql!("SELECT {columns} UNION ALL SELECT {nulls}", columns, nulls);
    let first = dir.join("first.arrow");
    let output = table("first", schema.clone(), Transport::SharedMemory, &first);
    run(&dir, &segment(sql.as_str(), vec![], output)).unwrap();
    for transport in [Transport::SharedMemory, Transport::Parquet] {
        let given = dir.join("given");
        let input = table("first", schema.clone(), Transport::SharedMemory, &first);
        let output = table("given", schema.clone(), transport, &given);
        run(&dir, &segment("SELECT * FROM first", vec![input], output)).unwrap();
        let input = table("given", schema.clone(), transport, &given);
        let out = dir.join("out.arrow");
        let output = table("out", schema.clone(), Transport::SharedMemory, &out);
        run(&dir, &segment("SELECT * FROM given", vec![input], output)).unwrap();
        assert_eq!(whole(&out), whole(&first));
        // The SQL sees the type, not a text.
        let sql = "SELECT 'n' AS n FROM given WHERE c1->>'$.a[0]' = '1' AND c3[3] = 3 \
                   AND c6.\"el año\".at IS NOT NULL AND c7['a'][1] = 1.25";
        let input = table("given", schema.clone(), transport, &given);
        let text = Arc::new(Schema::new(vec![Field::new("n", DataType::Utf8, true)]));
        let output = table("seen", text, Transport::SharedMemory, &out);
        run(&dir, &segment(sql, vec![input], output)).unwrap();
        assert_eq!(read_ipc(&out).1[0].num_rows(), 1);
    }
}

/// A value DuckDB gives in a type its schema does not declare is never converted.
#[test]
fn mg_req_0604_a_type_without_an_equivalent_fails_on_duckdb() {
    let dir = scratch();
    let schema = Arc::new(Schema::new(vec![Field::new("n", DataType::Int64, true)]));
    for data_type in ["HUGEINT", "VARCHAR", "DECIMAL(18,0)", "INTEGER[]"] {
        let out = dir.join("held.arrow");
        let output = table("held", schema.clone(), Transport::SharedMemory, &out);
        let held = SqlText::external(data_type);
        let sql = sql!("SELECT CAST(NULL AS {held}) AS n", held);
        let error = run(&dir, &segment(sql.as_str(), vec![], output)).unwrap_err();
        assert_eq!(error.code(), Some("MG-0101"), "{data_type}: {error}");
        assert!(error.to_string().contains(data_type), "{error}");
    }
}

#[test]
fn mg_req_0180_exact_widening_is_accepted_on_duckdb() {
    let dir = scratch();
    let schema = Arc::new(Schema::new(vec![
        Field::new("id", DataType::Int64, true),
        Field::new("amount", DataType::Decimal128(14, 1), true),
    ]));
    let out = dir.join("widened.arrow");
    let output = table("widened", schema.clone(), Transport::SharedMemory, &out);
    let sql = "SELECT 1 AS id, 1.5 AS amount";
    run(&dir, &segment(sql, vec![], output)).unwrap();
    let (read_schema, batches) = read_ipc(&out);
    assert_eq!(read_schema, schema);
    assert_eq!(batches.iter().map(RecordBatch::num_rows).sum::<usize>(), 1);

    let narrow = Arc::new(Schema::new(vec![Field::new("id", DataType::Int32, true)]));
    let out = dir.join("narrowed.arrow");
    let output = table("narrowed", narrow, Transport::SharedMemory, &out);
    let error = run(&dir, &segment("SELECT 1::BIGINT AS id", vec![], output)).unwrap_err();
    assert_eq!(error.code(), Some("MG-0101"), "{error}");
}

#[test]
fn mg_req_0633_duckdb_streams_a_result_in_several_batches() {
    let dir = scratch();
    let database = RealDatabase::new(&dir.join("cache"));
    let mut session = database.connect(&DatabaseLocation::InMemory).unwrap();
    let mut calls = 0;
    let mut rows = 0;
    session
        .query_arrow_each(
            &sql!("SELECT range AS id FROM range(?)"),
            &[SqlValue::Integer(10_000)],
            &mut |batch| {
                calls += 1;
                rows += batch.num_rows();
                Ok(())
            },
        )
        .unwrap();
    assert_eq!(rows, 10_000);
    assert!(calls > 1, "{calls} batches");
}

#[test]
fn mg_req_0710_rejected_sql_names_the_model_and_duckdb_message() {
    let dir = scratch();
    let schema = events_schema(DataType::Int64);
    let out = dir.join("out.arrow");
    let output = table("orders", schema, Transport::SharedMemory, &out);
    let sql = "SELECT id, amount, \"at\" FROM no_such_table";
    let error = run(&dir, &segment(sql, vec![], output)).unwrap_err();
    assert_eq!(error.code(), Some("MG-0708"));
    let EngineError::Sql { model, message } = &error else {
        panic!("not a SQL failure: {error}");
    };
    assert_eq!(model, "orders");
    assert!(message.to_string().contains("Catalog Error: "), "{message}");
    assert!(error.to_string().contains("orders"), "{error}");
}
