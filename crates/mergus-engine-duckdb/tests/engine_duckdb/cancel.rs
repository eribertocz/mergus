//! MG-REQ-0708.1 on the real DuckDB: a segment checks the run's cancel token between the
//! batches it streams, and stops with a typed cancellation that leaves no output file.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use arrow::datatypes::{DataType, Field, Schema};
use mergus_engine_duckdb::{Boundary, EngineError, Segment, Table, Transport, run_segment};
use mergus_ports::real::{RealClock, RealDatabase, RealFileSystem, RealRandom};
use mergus_ports::{CancelToken, Clock, FileSystem, PortError, Random, SeekRead, SqlText, sql};

/// The step's SQL: 200,000 rows, many DuckDB batches of 2048 rows.
const SQL: &str = "SELECT range AS id FROM range(200000)";

/// The bytes after which Ctrl-C arrives: a few batches into the output.
const CTRL_C_AFTER: u64 = 64 * 1024;

/// The real file system, which sets the token once `CTRL_C_AFTER` bytes of the output file
/// `output` are written, as Ctrl-C does while a segment streams.
struct CtrlC {
    output: PathBuf,
    cancel: CancelToken,
    written: Arc<AtomicU64>,
}

/// A stream of the output file that counts its bytes.
struct Counted {
    inner: Box<dyn Write + Send>,
    cancel: CancelToken,
    written: Arc<AtomicU64>,
}

impl Write for Counted {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let written = self.inner.write(buf)?;
        let total = self.written.fetch_add(written as u64, Ordering::SeqCst) + written as u64;
        if total > CTRL_C_AFTER {
            self.cancel.cancel();
        }
        Ok(written)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

impl FileSystem for CtrlC {
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError> {
        RealFileSystem.read(path)
    }

    fn open(&self, path: &Path) -> Result<Box<dyn SeekRead>, PortError> {
        RealFileSystem.open(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Write + Send>, PortError> {
        let inner = RealFileSystem.create(path)?;
        if path != self.output {
            return Ok(inner);
        }
        Ok(Box::new(Counted {
            inner,
            cancel: self.cancel.clone(),
            written: self.written.clone(),
        }))
    }

    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        RealFileSystem.write(path, contents)
    }

    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        RealFileSystem.remove_file(path)
    }

    fn remove_dir_all(&self, path: &Path) -> Result<(), PortError> {
        RealFileSystem.remove_dir_all(path)
    }

    fn create_dir_all(&self, path: &Path) -> Result<(), PortError> {
        RealFileSystem.create_dir_all(path)
    }

    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>, PortError> {
        RealFileSystem.list_dir(path)
    }

    fn exists(&self, path: &Path) -> Result<bool, PortError> {
        RealFileSystem.exists(path)
    }
}

/// Returns a new, empty directory under the target directory of the tests.
#[cfg(test)]
fn scratch() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "mergus-engine-duckdb-cancel-{:016x}",
        RealRandom::new().next_u64()
    ));
    RealFileSystem.create_dir_all(&dir).unwrap();
    dir
}

/// A segment of the rows of `SQL` whose output goes to `path` with `transport`.
#[cfg(test)]
fn segment(transport: Transport, path: &Path) -> Segment {
    let schema = Arc::new(Schema::new(vec![Field::new("id", DataType::Int64, true)]));
    Segment {
        sql: SqlText::external(SQL),
        params: vec![],
        macros: vec![],
        catalogs: Vec::new(),
        snapshot: None,
        duckdb_files: Vec::new(),
        postgres: Vec::new(),
        in_place: Vec::new(),
        inputs: Vec::new(),
        output: Table {
            name: "ids".to_owned(),
            schema,
            boundary: Boundary {
                transport,
                path: path.to_path_buf(),
            },
        },
    }
}

#[test]
fn mg_req_0708_segment_stops_between_batches() {
    let dir = scratch();
    let output = dir.join("ids.arrow");
    let cancel = CancelToken::new();
    let written = Arc::new(AtomicU64::new(0));
    let files = CtrlC {
        output: output.clone(),
        cancel: cancel.clone(),
        written: written.clone(),
    };
    let database = RealDatabase::new(&dir.join("cache"));
    let segment = segment(Transport::SharedMemory, &output);
    let error = run_segment(&database, &files, &segment, &cancel).unwrap_err();
    assert!(matches!(error, EngineError::Cancelled), "{error:?}");
    assert_eq!(error.code(), None);
    // The segment stopped at the batch after Ctrl-C, far from its 1.6 MB of rows, and
    // removed its partial output.
    assert!(written.load(Ordering::SeqCst) < 8 * CTRL_C_AFTER);
    assert!(!RealFileSystem.exists(&output).unwrap());
}

#[test]
fn mg_req_0708_cancelled_segment_opens_no_session() {
    let dir = scratch();
    let cancel = CancelToken::new();
    cancel.cancel();
    let database = RealDatabase::new(&dir.join("cache"));
    for (transport, name) in [
        (Transport::SharedMemory, "ids.arrow"),
        (Transport::Parquet, "ids.parquet"),
    ] {
        let output = dir.join(name);
        let segment = segment(transport, &output);
        let error = run_segment(&database, &RealFileSystem, &segment, &cancel).unwrap_err();
        assert!(matches!(error, EngineError::Cancelled), "{error:?}");
        assert_eq!(
            RealFileSystem.list_dir(&dir).unwrap(),
            Vec::<PathBuf>::new()
        );
    }
}

#[test]
fn mg_req_0708_cancel_interrupts_a_query_before_its_first_batch() {
    let dir = scratch();
    let database = RealDatabase::new(&dir.join("cache"));
    for (transport, name) in [
        (Transport::SharedMemory, "count.arrow"),
        (Transport::Parquet, "count.parquet"),
    ] {
        let output = dir.join(name);
        let mut segment = segment(transport, &output);
        // One row, after DuckDB has counted far more rows than the test waits for: the
        // query produces no batch before Ctrl-C.
        segment.sql = sql!("SELECT count(*) AS id FROM range(1000000000000)");
        let cancel = CancelToken::new();
        let ctrl_c = cancel.clone();
        let clock = RealClock::new();
        let started = clock.monotonic();
        let pressed = std::thread::spawn(move || {
            RealClock::new().sleep(std::time::Duration::from_millis(300));
            ctrl_c.cancel();
        });
        let error = run_segment(&database, &RealFileSystem, &segment, &cancel).unwrap_err();
        pressed.join().unwrap();
        assert!(matches!(error, EngineError::Cancelled), "{error:?}");
        let ran = clock.monotonic().elapsed() - started.elapsed();
        assert!(
            ran < std::time::Duration::from_secs(10),
            "the query ran {ran:?}"
        );
        assert!(!RealFileSystem.exists(&output).unwrap());
    }
    assert_eq!(
        RealFileSystem.list_dir(&dir).unwrap(),
        Vec::<PathBuf>::new()
    );
}
