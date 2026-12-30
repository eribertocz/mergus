//! MG-REQ-0679.3 on the real DuckDB: the rows of a segment given to its caller one batch at a
//! time, in no file, by a query that waits for whoever reads them.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use arrow::array::{AsArray, RecordBatch};
use arrow::datatypes::{DataType, Field, Int64Type, Schema};
use mergus_engine_duckdb::{
    Boundary, EngineError, Segment, SegmentRows, Table, Transport, read_segment,
};
use mergus_ports::real::{RealClock, RealDatabase, RealFileSystem};
use mergus_ports::{
    CancelToken, Clock, Database, DatabaseConnection, DatabaseLocation, DuckLakeCatalog, Extension,
    LoadedExtension, PortError, ResultColumn, SessionLock, SqlText, SqlValue,
};

/// The segment `sql` of the model `ids`, whose one column `id` is of the type `data_type`.
#[cfg(test)]
fn segment(sql: &str, data_type: DataType) -> Segment {
    Segment {
        sql: SqlText::external(sql),
        params: Vec::new(),
        macros: Vec::new(),
        catalogs: Vec::new(),
        snapshot: None,
        duckdb_files: Vec::new(),
        postgres: Vec::new(),
        in_place: Vec::new(),
        inputs: Vec::new(),
        output: Table {
            name: "ids".to_owned(),
            schema: Arc::new(Schema::new(vec![Field::new("id", data_type, true)])),
            boundary: Boundary {
                transport: Transport::SharedMemory,
                // No file can be created there: the rows must not need one.
                path: PathBuf::from("/nonexistent/ids.arrow"),
            },
        },
    }
}

/// The real DuckDB, which says when its session closes, and whose queries panic when `panics`.
#[derive(Clone)]
struct Watched {
    database: RealDatabase,
    closed: Arc<AtomicBool>,
    panics: bool,
}

/// A session of [`Watched`].
struct Session {
    inner: Box<dyn DatabaseConnection>,
    of: Watched,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.of.closed.store(true, Ordering::SeqCst);
    }
}

impl Database for Watched {
    fn connect(
        &self,
        location: &DatabaseLocation,
    ) -> Result<Box<dyn DatabaseConnection>, PortError> {
        Ok(Box::new(Session {
            inner: self.database.connect(location)?,
            of: self.clone(),
        }))
    }
}

impl DatabaseConnection for Session {
    fn interrupt_on(&mut self, cancel: &CancelToken) {
        self.inner.interrupt_on(cancel);
    }

    fn lock(&mut self, lock: &SessionLock) -> Result<(), PortError> {
        self.inner.lock(lock)
    }

    fn execute(&mut self, sql: &SqlText, params: &[SqlValue]) -> Result<usize, PortError> {
        self.inner.execute(sql, params)
    }

    fn query_arrow(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
    ) -> Result<Vec<RecordBatch>, PortError> {
        self.inner.query_arrow(sql, params)
    }

    fn query_arrow_each(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
        each: &mut dyn FnMut(RecordBatch) -> Result<(), PortError>,
    ) -> Result<(), PortError> {
        assert!(!self.of.panics, "a query that panics");
        self.inner.query_arrow_each(sql, params, each)
    }

    fn describe(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
    ) -> Result<Vec<ResultColumn>, PortError> {
        self.inner.describe(sql, params)
    }

    fn append_arrow(&mut self, table: &str, batch: &RecordBatch) -> Result<(), PortError> {
        self.inner.append_arrow(table, batch)
    }

    fn attach_ducklake(
        &mut self,
        catalog: &DuckLakeCatalog,
        access: &mergus_ports::DuckLakeAccess,
    ) -> Result<(), PortError> {
        self.inner.attach_ducklake(catalog, access)
    }

    fn load_extension(&mut self, extension: Extension) -> Result<(), PortError> {
        self.inner.load_extension(extension)
    }

    fn loaded_extensions(&self) -> Vec<LoadedExtension> {
        self.inner.loaded_extensions()
    }
}

/// [`Watched`], with its own directory of extensions.
#[cfg(test)]
fn watched(panics: bool) -> Watched {
    let cache = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("segment-rows");
    Watched {
        database: RealDatabase::new(&cache),
        closed: Arc::default(),
        panics,
    }
}

#[test]
fn mg_req_0679_a_reader_that_stops_closes_the_session_first() {
    let database = watched(false);
    let ids = segment(ENDLESS, DataType::Int64);
    let rows = read_segment(&database, &RealFileSystem, ids, &CancelToken::new()).unwrap();
    assert!(!database.closed.load(Ordering::SeqCst));
    drop(rows);
    assert!(database.closed.load(Ordering::SeqCst));
}

#[test]
fn mg_req_0679_a_query_that_panics_is_not_the_end_of_the_rows() {
    let ids = segment(ENDLESS, DataType::Int64);
    let mut rows = read_segment(&watched(true), &RealFileSystem, ids, &CancelToken::new()).unwrap();
    assert!(rows.next().unwrap().is_err());
    assert!(rows.next().is_none());
}

/// The rows of `segment`, on a database of its own.
#[cfg(test)]
fn read(segment: Segment, cancel: &CancelToken) -> Result<SegmentRows, EngineError> {
    let cache = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("segment-rows");
    read_segment(&RealDatabase::new(&cache), &RealFileSystem, segment, cancel)
}

/// More rows than any test reads: only a query that waits for its reader ends in time.
const ENDLESS: &str = "SELECT range AS id FROM range(1000000000000)";

#[test]
fn mg_req_0679_rows_of_a_segment_come_in_batches_and_no_file() {
    let ids = segment("SELECT range AS id FROM range(10000)", DataType::Int64);
    let mut next = 0;
    let mut batches = 0;
    for batch in read(ids, &CancelToken::new()).unwrap() {
        let batch = batch.unwrap();
        for id in batch.column(0).as_primitive::<Int64Type>().values() {
            assert_eq!(*id, next);
            next += 1;
        }
        batches += 1;
    }
    assert_eq!(next, 10_000);
    assert!(batches > 1, "{batches}");

    let none = segment("SELECT range AS id FROM range(0)", DataType::Int64);
    let mut rows = read(none, &CancelToken::new()).unwrap();
    // Ended, it stays so.
    for _ in 0..2 {
        assert!(
            rows.next()
                .is_none_or(|batch| batch.unwrap().num_rows() == 0)
        );
    }
}

#[test]
fn mg_req_0679_a_reader_that_stops_ends_the_query() {
    let mut rows = read(segment(ENDLESS, DataType::Int64), &CancelToken::new()).unwrap();
    assert!(rows.next().unwrap().unwrap().num_rows() > 0);
    drop(rows);
    // Also one that read nothing.
    drop(read(segment(ENDLESS, DataType::Int64), &CancelToken::new()).unwrap());
}

/// A sum of more rows than any test waits for: no batch comes before it ends.
const NO_BATCH: &str = "SELECT CAST(sum(sin(range)) AS BIGINT) AS id FROM range(1000000000000)";

#[test]
fn mg_req_0679_a_reader_that_stops_interrupts_a_query_without_a_batch_yet() {
    let clock = RealClock::new();
    let started = clock.monotonic().elapsed();
    let since = |clock: &RealClock| clock.monotonic().elapsed().saturating_sub(started);
    drop(read(segment(NO_BATCH, DataType::Int64), &CancelToken::new()).unwrap());
    assert!(since(&clock) < Duration::from_secs(30));

    // The caller's token does so too, while the reader waits for the first batch.
    let cancel = CancelToken::new();
    let mut rows = read(segment(NO_BATCH, DataType::Int64), &cancel).unwrap();
    let set = thread::spawn(move || {
        RealClock::new().sleep(Duration::from_millis(200));
        cancel.cancel();
    });
    let last = rows.next().and_then(Result::err);
    assert!(matches!(last, Some(EngineError::Cancelled)), "{last:?}");
    set.join().unwrap();
    assert!(since(&clock) < Duration::from_secs(60));
}

#[test]
fn mg_req_0708_a_cancelled_reading_stops() {
    let cancel = CancelToken::new();
    let mut rows = read(segment(ENDLESS, DataType::Int64), &cancel).unwrap();
    assert!(rows.next().unwrap().is_ok());
    cancel.cancel();
    // At most the batch the query waited with comes before the end.
    let last = rows.by_ref().take(10).find_map(Result::err);
    assert!(matches!(last, Some(EngineError::Cancelled)), "{last:?}");
    assert!(rows.next().is_none());
    // A set token opens no session.
    let refused = read(segment(ENDLESS, DataType::Int64), &cancel);
    assert!(matches!(refused.err(), Some(EngineError::Cancelled)));
}

#[test]
fn mg_req_0180_rows_of_another_type_than_declared_are_refused_before_any() {
    let error = read(segment(ENDLESS, DataType::Int32), &CancelToken::new());
    assert_eq!(error.err().and_then(|error| error.code()), Some("MG-0101"));
    // A type DuckDB holds no value of exactly is refused before the session opens.
    let nested = DataType::Time64(arrow::datatypes::TimeUnit::Microsecond);
    let error = read(segment(ENDLESS, nested), &CancelToken::new());
    assert_eq!(error.err().and_then(|error| error.code()), Some("MG-0101"));
}

#[test]
fn mg_req_0134_a_reading_fails_as_a_segment_does() {
    // DuckDB finds out while it computes the rows: the failure is the last item.
    let late = "SELECT CASE WHEN range < 5000 THEN range \
                ELSE CAST('x' || range AS BIGINT) END AS id FROM range(10000)";
    let mut rows = read(segment(late, DataType::Int64), &CancelToken::new()).unwrap();
    let error = rows.by_ref().take(100).find_map(Result::err).unwrap();
    assert_eq!(error.code(), Some("MG-0708"), "{error}");
    assert!(error.to_string().contains("model `ids`"), "{error}");
    assert!(rows.next().is_none());
    // The session is locked before the text runs.
    let file = "SELECT 1::BIGINT AS id FROM read_text('/etc/hostname')";
    let error = read(segment(file, DataType::Int64), &CancelToken::new());
    assert_eq!(error.err().and_then(|error| error.code()), Some("MG-0103"));
}
