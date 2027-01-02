//! MG-REQ-0180: the checks of a segment before it reads or writes a row, with the simulated
//! ports.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow::array::{Array, ArrayRef, Int32Array, Int64Array, StringArray};
use arrow::datatypes::{DataType, Field, Schema, SchemaRef};
use arrow::ipc::reader::FileReader;
use arrow::record_batch::RecordBatch;
use mergus_engine_duckdb::{Boundary, EngineError, Segment, Table, Transport, run_shaped_segment};
use mergus_ports::{
    CancelToken, Database, FileSystem, PortError, ResultColumn, SeekRead, SqlText, SqlValue,
};
use mergus_sim::{DatabaseFaults, SimDatabase, SimFileSystem};

/// Runs `segment` with a cancel token that is never set.
#[cfg(test)]
fn run_segment(
    database: &dyn Database,
    files: &dyn FileSystem,
    segment: &Segment,
) -> Result<(), EngineError> {
    mergus_engine_duckdb::run_segment(database, files, segment, &CancelToken::new())
}

const SQL: &str = "SELECT id FROM orders";

#[cfg(test)]
fn ids(data_type: DataType) -> SchemaRef {
    Arc::new(Schema::new(vec![Field::new("id", data_type, true)]))
}

#[cfg(test)]
fn table(name: &str, schema: SchemaRef, transport: Transport, path: &str) -> Table {
    let boundary = Boundary {
        transport,
        path: PathBuf::from(path),
    };
    Table {
        name: name.to_owned(),
        schema,
        boundary,
    }
}

#[cfg(test)]
fn segment(output: Table, inputs: Vec<Table>) -> Segment {
    Segment {
        sql: SqlText::external(SQL),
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
fn arrow_output() -> Table {
    let schema = ids(DataType::Int64);
    table(
        "orders_out",
        schema,
        Transport::SharedMemory,
        "/work/out.arrow",
    )
}

/// A database that describes the step's result with `described`, the DuckDB type of `id`.
#[cfg(test)]
fn database(described: &str) -> SimDatabase {
    let database = SimDatabase::new(7, DatabaseFaults::default());
    let names: ArrayRef = Arc::new(StringArray::from(vec!["id"]));
    let types: ArrayRef = Arc::new(StringArray::from(vec![described]));
    let description =
        RecordBatch::try_from_iter([("column_name", names), ("column_type", types)]).unwrap();
    database.record_query(format!("DESCRIBE {SQL}"), vec![], vec![description]);
    database.record_query(SQL, vec![], vec![]);
    database
}

#[cfg(test)]
fn work() -> SimFileSystem {
    let files = SimFileSystem::new();
    files.create_dir_all(Path::new("/work")).unwrap();
    files
}

#[test]
fn mg_req_0180_zero_rows_of_another_type_fail() {
    let files = work();
    let wrong = database("HUGEINT");
    let error = run_segment(&wrong, &files, &segment(arrow_output(), vec![])).unwrap_err();
    assert_eq!(error.code(), Some("MG-0101"), "{error}");
    assert!(
        matches!(&error, EngineError::Unrepresentable { table, column, .. }
        if table == "orders_out" && column == "id")
    );
    assert!(!files.exists(Path::new("/work/out.arrow")).unwrap());

    let right = database("BIGINT");
    run_segment(&right, &files, &segment(arrow_output(), vec![])).unwrap();
    assert!(files.exists(Path::new("/work/out.arrow")).unwrap());
}

/// MG-REQ-0630.5: the columns that a query has over its data say what is run, or that it is not.
#[test]
fn mg_req_0630_5_a_segment_runs_by_the_columns_its_data_give() {
    let query = SqlText::external(SQL);
    let run = |files: &SimFileSystem, is_expected: bool| {
        let segment = Segment {
            sql: SqlText::external("SELECT 1"),
            ..segment(
                table(
                    "orders_out",
                    Arc::new(Schema::empty()),
                    Transport::SharedMemory,
                    "/work/out.arrow",
                ),
                vec![],
            )
        };
        let by_columns = |given: &[ResultColumn]| {
            assert_eq!(given.len(), 1);
            is_expected.then(|| (SqlText::external(SQL), ids(DataType::Int64)))
        };
        let shaped = (&segment, (&query, &by_columns as _));
        let database = database("BIGINT");
        let id = ResultColumn {
            name: "id".to_owned(),
            data_type: "BIGINT".to_owned(),
        };
        database.record_describe(SQL, vec![], vec![id]);
        run_shaped_segment(&database, files, shaped, &CancelToken::new())
    };
    let files = work();
    let error = run(&files, false).unwrap_err();
    assert!(matches!(&error, EngineError::OtherColumns { model } if model == "orders_out"));
    let output = Path::new("/work/out.arrow");
    assert!(!files.exists(output).unwrap());
    run(&files, true).unwrap();
    let written = FileReader::try_new(files.open(output).unwrap(), None).unwrap();
    assert_eq!(written.schema(), ids(DataType::Int64));
}

#[test]
fn mg_req_0180_undeclarable_output_fails_before_the_session() {
    let files = work();
    let database = database("BIGINT");
    let half = table(
        "orders_out",
        ids(DataType::Float16),
        Transport::Parquet,
        "/w/o.parquet",
    );
    let error = run_segment(&database, &files, &segment(half, vec![])).unwrap_err();
    assert_eq!(error.code(), Some("MG-0101"), "{error}");
    assert!(
        matches!(&error, EngineError::Unrepresentable { table, column, .. }
        if table == "orders_out" && column == "id")
    );

    let twice = Arc::new(Schema::new(vec![
        Field::new("id", DataType::Int64, true),
        Field::new("id", DataType::Int64, true),
    ]));
    let output = table(
        "orders_out",
        twice,
        Transport::SharedMemory,
        "/work/out.arrow",
    );
    let error = run_segment(&database, &files, &segment(output, vec![])).unwrap_err();
    assert_eq!(error.code(), Some("MG-0101"), "{error}");
    assert!(error.to_string().contains("twice"), "{error}");
    assert!(database.executed().is_empty());
}

#[test]
fn mg_req_0633_output_table_is_apart_from_an_input_of_its_name() {
    let files = work();
    let database = database("BIGINT");
    let input = table(
        "mergus_output",
        ids(DataType::Int64),
        Transport::Parquet,
        "/w/i.parquet",
    );
    let path = SqlValue::Text("/w/i.parquet".to_owned());
    database.record_execute("SET VARIABLE \"mergus_input_0\" = ?", vec![path], 0);
    let file = "read_parquet(getvariable('mergus_input_0'))";
    let names: ArrayRef = Arc::new(StringArray::from(vec!["id"]));
    let types: ArrayRef = Arc::new(StringArray::from(vec!["BIGINT"]));
    let description =
        RecordBatch::try_from_iter([("column_name", names), ("column_type", types)]).unwrap();
    database.record_query(
        format!("DESCRIBE SELECT * FROM {file}"),
        vec![],
        vec![description],
    );
    let view = "CREATE VIEW \"mergus_output\" AS SELECT \"id\" FROM \
                read_parquet(getvariable('mergus_input_0'))";
    database.record_execute(view, vec![], 0);
    let create = "CREATE TABLE \"mergus_output\" (\"id\" BIGINT)";
    database.record_execute(create, vec![], 0);
    let copy = "COPY \"mergus_output\" TO ? (FORMAT parquet)";
    let out = SqlValue::Text("/w/o.parquet".to_owned());
    database.record_execute(copy, vec![out.clone()], 0);
    let output = table(
        "orders_out",
        ids(DataType::Int64),
        Transport::Parquet,
        "/w/o.parquet",
    );
    run_segment(&database, &files, &segment(output, vec![input])).unwrap();
    let executed = database.executed();
    assert!(executed.contains(&(create.to_owned(), vec![])));
    assert!(executed.contains(&(copy.to_owned(), vec![out])));
}

#[test]
fn mg_req_0180_result_widened_exactly_is_accepted() {
    let files = work();
    let database = database("INTEGER");
    let small: ArrayRef = Arc::new(Int32Array::from(vec![Some(1), None]));
    let rows = RecordBatch::try_from_iter([("id", small)]).unwrap();
    database.record_query(SQL, vec![], vec![rows]);
    run_segment(&database, &files, &segment(arrow_output(), vec![])).unwrap();
    let bytes = files.read(Path::new("/work/out.arrow")).unwrap();
    let reader =
        arrow::ipc::reader::FileReader::try_new(std::io::Cursor::new(bytes), None).unwrap();
    let batches: Vec<RecordBatch> = reader.map(|batch| batch.unwrap()).collect();
    let expected = Int64Array::from(vec![Some(1), None]);
    assert_eq!(batches[0].column(0).to_data(), expected.to_data());
}

/// A file system whose streams fail after `limit` bytes.
struct Failing {
    inner: SimFileSystem,
    limit: usize,
}

struct FailingWriter {
    inner: Box<dyn Write + Send>,
    left: usize,
}

impl Write for FailingWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.left {
            return Err(io::Error::other("the disk is full"));
        }
        self.left -= bytes.len();
        self.inner.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

impl FileSystem for Failing {
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError> {
        self.inner.read(path)
    }
    fn open(&self, path: &Path) -> Result<Box<dyn SeekRead>, PortError> {
        self.inner.open(path)
    }
    fn create(&self, path: &Path) -> Result<Box<dyn Write + Send>, PortError> {
        let inner = self.inner.create(path)?;
        Ok(Box::new(FailingWriter {
            inner,
            left: self.limit,
        }))
    }
    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.inner.write(path, contents)
    }
    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        self.inner.remove_file(path)
    }
    fn create_dir_all(&self, path: &Path) -> Result<(), PortError> {
        self.inner.create_dir_all(path)
    }
    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>, PortError> {
        self.inner.list_dir(path)
    }
    fn exists(&self, path: &Path) -> Result<bool, PortError> {
        self.inner.exists(path)
    }
}

#[test]
fn mg_req_0633_failed_boundary_write_leaves_no_file() {
    let files = Failing {
        inner: work(),
        limit: 16,
    };
    let database = database("BIGINT");
    let ids: ArrayRef = Arc::new(Int64Array::from(vec![1, 2, 3]));
    database.record_query(
        SQL,
        vec![],
        vec![RecordBatch::try_from_iter([("id", ids)]).unwrap()],
    );
    let error = run_segment(&database, &files, &segment(arrow_output(), vec![])).unwrap_err();
    assert!(matches!(error, EngineError::Boundary { .. }), "{error}");
    assert!(!files.exists(Path::new("/work/out.arrow")).unwrap());
}
