//! MG-REQ-0279: `read_at` gives its batches as the storage produces them. The simulated
//! `Database` replays recorded batches one by one, and a wrapper counts those it produced.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use arrow::array::{ArrayRef, Int64Array, RecordBatch};
use mergus_adapter::{AdapterError, RowFilter, StorageAdapter, VersionRef, WriteMode};
use mergus_adapter_ducklake::DuckLakeAdapter;
use mergus_ports::real::RealClock;
use mergus_ports::{
    Clock, Database, DatabaseConnection, DatabaseLocation, DuckLakeCatalog, Extension,
    LoadedExtension, Message, PortError, SqlText, SqlValue, Timestamp,
};
use mergus_sim::{ClockFaults, DatabaseFaults, SimClock, SimDatabase};

const SNAPSHOT_EXISTS: &str =
    "SELECT count(*) AS found FROM ducklake_snapshots(?) WHERE snapshot_id = ?";
const READ_ORDERS: &str = "SELECT * FROM \"lake\".\"main\".\"orders\" AT (VERSION => ?)";
const CREATE_STAGE: &str = "CREATE TABLE \"mergus_stage_0\" (\"id\" BIGINT)";

/// The batches of the version read.
const BATCHES: usize = 20;

/// The most batches the adapter may hold: the first one, or the one its thread waits with,
/// and the one being handed over.
const HELD: usize = 2;

/// A database that counts the batches its connections produce, and fails after `fail_after`.
#[derive(Clone)]
struct Counting {
    inner: SimDatabase,
    produced: Arc<AtomicUsize>,
    fail_after: usize,
    /// Whether the driver panics where it would fail.
    panics: Arc<AtomicBool>,
}

/// A connection of [`Counting`].
struct CountingConnection {
    inner: Box<dyn DatabaseConnection>,
    counting: Counting,
}

/// A connection takes time to close, as one that ends a query does: who does not wait for it
/// sees it open.
impl Drop for CountingConnection {
    fn drop(&mut self) {
        RealClock::new().sleep(Duration::from_millis(50));
    }
}

impl Database for Counting {
    fn connect(
        &self,
        location: &DatabaseLocation,
    ) -> Result<Box<dyn DatabaseConnection>, PortError> {
        Ok(Box::new(CountingConnection {
            inner: self.inner.connect(location)?,
            counting: self.clone(),
        }))
    }
}

impl DatabaseConnection for CountingConnection {
    fn connect_again(&mut self) -> Result<Box<dyn DatabaseConnection>, PortError> {
        Ok(Box::new(Self {
            inner: self.inner.connect_again()?,
            counting: self.counting.clone(),
        }))
    }

    fn execute(&mut self, sql: &SqlText, params: &[SqlValue]) -> Result<usize, PortError> {
        self.inner.execute(sql, params)
    }

    fn query_arrow(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
    ) -> Result<Vec<RecordBatch>, PortError> {
        let batches = self.inner.query_arrow(sql, params)?;
        if sql.as_str() == READ_ORDERS {
            self.counting
                .produced
                .fetch_add(batches.len(), Ordering::SeqCst);
        }
        Ok(batches)
    }

    fn query_arrow_each(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
        each: &mut dyn FnMut(RecordBatch) -> Result<(), PortError>,
    ) -> Result<(), PortError> {
        let counting = &self.counting;
        self.inner.query_arrow_each(sql, params, &mut |batch| {
            if counting.produced.fetch_add(1, Ordering::SeqCst) == counting.fail_after {
                if counting.panics.load(Ordering::SeqCst) {
                    std::panic::resume_unwind(Box::new("a defect of the driver"));
                }
                return Err(PortError::Failed(Message::said("the disk is gone")));
            }
            each(batch)
        })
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

/// One batch of the column `id` holding `id`.
#[cfg(test)]
fn batch(id: usize) -> RecordBatch {
    let ids: ArrayRef = Arc::new(Int64Array::from(vec![i64::try_from(id).unwrap()]));
    RecordBatch::try_from_iter([("id", ids)]).unwrap()
}

/// An adapter over a table `orders` of [`BATCHES`] batches at version 1, whose storage fails
/// after `fail_after` of them.
#[cfg(test)]
fn orders(fail_after: usize) -> (Counting, DuckLakeAdapter) {
    let inner = SimDatabase::new(1, DatabaseFaults::default());
    let found: ArrayRef = Arc::new(Int64Array::from(vec![1]));
    let found = RecordBatch::try_from_iter([("found", found)]).unwrap();
    let exists = vec![SqlValue::Text("lake".to_owned()), SqlValue::Integer(1)];
    inner.record_query(SNAPSHOT_EXISTS, exists, vec![found]);
    let rows = (0..BATCHES).map(batch).collect();
    inner.record_query(READ_ORDERS, vec![SqlValue::Integer(1)], rows);
    inner.record_execute(CREATE_STAGE, Vec::new(), 0);
    let database = Counting {
        inner,
        produced: Arc::default(),
        fail_after,
        panics: Arc::default(),
    };
    let catalog = DuckLakeCatalog {
        alias: "lake".to_owned(),
        metadata: "metadata.ducklake".to_owned(),
        data_path: "data/".to_owned(),
        encrypted: false,
        writer: None,
    };
    let clock = SimClock::new(1, Timestamp::from_unix_nanos(0), ClockFaults::default());
    let adapter = DuckLakeAdapter::open(&database, &catalog, Arc::new(clock)).unwrap();
    (database, adapter)
}

#[test]
fn mg_req_0279_read_at_streams_in_bounded_memory() {
    let (database, adapter) = orders(usize::MAX);
    let stream = adapter.read_at("orders", &VersionRef::new("1")).unwrap();
    let mut taken = 0;
    for read in stream {
        assert_eq!(read.unwrap(), batch(taken));
        taken += 1;
        // MG-REQ-0279.1: what storage gave beyond what the caller took is what is held.
        let produced = database.produced.load(Ordering::SeqCst);
        assert!(
            produced <= taken + HELD,
            "{produced} batches read from storage for {taken} taken"
        );
    }
    assert_eq!(taken, BATCHES);
}

#[test]
fn mg_req_0279_a_dropped_stream_stops_the_read() {
    let (database, adapter) = orders(usize::MAX);
    let connections = || Arc::strong_count(&database.produced);
    let before = connections();
    let mut stream = adapter.read_at("orders", &VersionRef::new("1")).unwrap();
    stream.next().unwrap().unwrap();
    assert!(connections() > before);
    drop(stream);
    // Its connection is closed once the stream is dropped, not some time later.
    assert_eq!(connections(), before);
    let produced = database.produced.load(Ordering::SeqCst);
    assert!(produced <= 1 + HELD, "{produced}");
}

#[test]
fn mg_req_0279_a_table_is_written_from_its_own_stream() {
    // What writes a kept table back (MG-REQ-0906.4) does it: the write must not wait for the read to end.
    let (database, mut adapter) = orders(usize::MAX);
    let stream = adapter.read_at("orders", &VersionRef::new("1")).unwrap();
    adapter.write("orders", WriteMode::Replace, stream).unwrap();
    assert_eq!(database.inner.appended("mergus_stage_0").len(), BATCHES);
}

#[test]
fn mg_req_0279_a_failure_in_the_stream_is_an_error_never_an_end() {
    let (_, adapter) = orders(3);
    let read: Vec<_> = adapter
        .read_at("orders", &VersionRef::new("1"))
        .unwrap()
        .collect();
    assert_eq!(read.len(), 4);
    let error = read[3].as_ref().unwrap_err().to_string();
    assert!(error.contains("the disk is gone"), "{error}");
    // Nor is the end of a thread that did not finish.
    let (database, adapter) = orders(3);
    database.panics.store(true, Ordering::SeqCst);
    let read: Vec<_> = adapter
        .read_at("orders", &VersionRef::new("1"))
        .unwrap()
        .collect();
    assert_eq!(read.len(), 4);
    let error = read[3].as_ref().unwrap_err().to_string();
    assert!(error.contains("the read of a table stopped"), "{error}");
}

/// MG-REQ-0285.2: given keys are joined in SQL, and their staging table goes with the read,
/// whether it ends or fails to start.
#[test]
fn mg_req_0285_2_the_stage_of_the_keys_is_dropped() {
    let drop = "DROP TABLE IF EXISTS \"mergus_stage_0\"";
    let join = "SELECT t.* FROM (SELECT * FROM \"lake\".\"main\".\"orders\" AT (VERSION => ?)) AS t \
                SEMI JOIN \"mergus_stage_0\" AS k ON t.\"id\" IS NOT DISTINCT FROM k.\"id\"";
    let dropped = |database: &Counting| {
        let executed = database.inner.executed().into_iter();
        executed.filter(|(sql, _)| sql == drop).count()
    };
    let version = VersionRef::new("1");
    let keys = RowFilter::Keys(batch(7));
    let (database, adapter) = orders(BATCHES);
    database
        .inner
        .record_query(join, vec![SqlValue::Integer(1)], vec![batch(7)]);
    let rows = adapter.read_rows_at("orders", &version, &keys).unwrap();
    assert_eq!(rows.map(Result::unwrap).collect::<Vec<_>>(), [batch(7)]);
    assert_eq!(database.inner.appended("mergus_stage_0"), [batch(7)]);
    assert_eq!(dropped(&database), 1);
    let (database, adapter) = orders(BATCHES);
    let unknown = VersionRef::new("none");
    assert!(adapter.read_rows_at("orders", &unknown, &keys).is_err());
    assert_eq!(dropped(&database), 1);
}

/// MG-REQ-0285.2: the narrower forms are SQL predicates with their values bound.
#[test]
fn mg_req_0285_2_rows_are_selected_by_bound_predicates() {
    let (counting, adapter) = orders(BATCHES);
    let version = VersionRef::new("1");
    let load = "SELECT * FROM \"lake\".\"main\".\"orders\" AT (VERSION => ?) WHERE \"load\" = ?";
    let after = "SELECT * FROM \"lake\".\"main\".\"orders\" AT (VERSION => ?) WHERE \"load\" > ?";
    let bound = vec![
        SqlValue::Integer(1),
        SqlValue::Text("x' OR true".to_owned()),
    ];
    counting
        .inner
        .record_query(load, bound.clone(), vec![batch(1)]);
    counting
        .inner
        .record_query(after, bound, vec![batch(2), batch(3)]);
    let (column, load_id) = ("load".to_owned(), "x' OR true".to_owned());
    let of_load = RowFilter::Load {
        column: column.clone(),
        load_id: load_id.clone(),
    };
    let rows = adapter.read_rows_at("orders", &version, &of_load).unwrap();
    assert_eq!(rows.map(Result::unwrap).collect::<Vec<_>>(), [batch(1)]);
    let after = RowFilter::LoadsAfter { column, load_id };
    let rows = adapter.read_rows_at("orders", &version, &after).unwrap();
    assert_eq!(rows.map(Result::unwrap).count(), 2);
}

#[test]
fn read_at_an_unknown_version_fails_typed() {
    let (counting, adapter) = orders(BATCHES);
    let none: ArrayRef = Arc::new(Int64Array::from(vec![0]));
    let none = RecordBatch::try_from_iter([("found", none)]).unwrap();
    let exists = vec![SqlValue::Text("lake".to_owned()), SqlValue::Integer(9)];
    counting
        .inner
        .record_query(SNAPSHOT_EXISTS, exists, vec![none]);
    for version in ["9", "not a snapshot"] {
        let error = adapter
            .read_at("orders", &VersionRef::new(version))
            .err()
            .unwrap();
        let AdapterError::VersionUnavailable { table, version: at } = error else {
            panic!("not a `VersionUnavailable` error: {error}");
        };
        assert_eq!((table.as_str(), at.as_str()), ("orders", version));
    }
}
