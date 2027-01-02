//! MG-REQ-0716: an input that does not fit in the memory share of its session is read from a
//! file, never copied into memory whole, and gives the same rows.

use std::num::NonZeroU32;
use std::path::Path;
use std::sync::{Arc, Mutex};

use arrow::array::{ArrayRef, Int64Array, StringArray};
use arrow::datatypes::{DataType, Field, Schema, SchemaRef};
use arrow::ipc::writer::FileWriter;
use arrow::record_batch::RecordBatch;
use mergus_engine_duckdb::{EngineError, Segment, Transport, run_segment};
use mergus_ports::real::{RealDatabase, RealFileSystem};
use mergus_ports::{
    CancelToken, Database, DatabaseConnection, DatabaseLocation, DuckLakeCatalog, Extension,
    FileSystem, LoadedExtension, PortError, SessionLimit, SessionLock, SqlText, SqlValue,
};

use crate::real::{read_ipc, scratch, segment, table};

/// The rows of one batch of an input.
const ROWS: i64 = 10_000;

/// The rows appended to the sessions at each location.
type Appended = Arc<Mutex<Vec<(DatabaseLocation, usize)>>>;

/// A database that records what is appended to its sessions, and how many are open at once.
struct Recorded {
    inner: Box<dyn Database>,
    appended: Appended,
    /// The sessions open now.
    open: Arc<()>,
    /// The most sessions open at once.
    most: Mutex<usize>,
}

#[cfg(test)]
impl Database for Recorded {
    fn connect(
        &self,
        location: &DatabaseLocation,
    ) -> Result<Box<dyn DatabaseConnection>, PortError> {
        let session = Session {
            inner: self.inner.connect(location)?,
            location: location.clone(),
            appended: Arc::clone(&self.appended),
            _open: Arc::clone(&self.open),
        };
        let mut most = self.most.lock().unwrap();
        *most = (*most).max(Arc::strong_count(&self.open) - 1);
        Ok(Box::new(session))
    }

    fn session_limit(&self) -> Option<SessionLimit> {
        self.inner.session_limit()
    }
}

/// A session of [`Recorded`].
struct Session {
    inner: Box<dyn DatabaseConnection>,
    location: DatabaseLocation,
    appended: Appended,
    _open: Arc<()>,
}

#[cfg(test)]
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
        self.inner.query_arrow_each(sql, params, each)
    }

    fn append_arrow(&mut self, table: &str, batch: &RecordBatch) -> Result<(), PortError> {
        let rows = (self.location.clone(), batch.num_rows());
        self.appended.lock().unwrap().push(rows);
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

/// The columns of an input.
#[cfg(test)]
fn schema() -> SchemaRef {
    Arc::new(Schema::new(vec![
        Field::new("id", DataType::Int64, true),
        Field::new("text", DataType::Utf8, true),
    ]))
}

/// Writes `batches` batches of rows that do not compress at `path`.
#[cfg(test)]
fn write(path: &Path, batches: i64) {
    let stream = RealFileSystem.create(path).unwrap();
    let mut writer = FileWriter::try_new(stream, &schema()).unwrap();
    for batch in 0..batches {
        let ids = batch * ROWS..(batch + 1) * ROWS;
        // Multiplying by an odd number spreads the bits of the number.
        let text = ids.clone().map(|id| {
            let spread = |by: u64| id.cast_unsigned().wrapping_mul(by);
            let (a, b) = (0x9e37_79b9_7f4a_7c15, 0xc2b2_ae3d_27d4_eb4f);
            format!("{:016x}{:016x}{:016x}", spread(a), spread(b), spread(a ^ b))
        });
        let columns: [ArrayRef; 2] = [
            Arc::new(Int64Array::from_iter_values(ids.clone())),
            Arc::new(StringArray::from_iter_values(text)),
        ];
        let rows = RecordBatch::try_new(schema(), columns.to_vec()).unwrap();
        writer.write(&rows).unwrap();
    }
    writer.finish().unwrap();
}

/// What one run of `segment` left: its rows, what it appended, and the most sessions it had
/// open at once.
type Ran = (Vec<RecordBatch>, Vec<(DatabaseLocation, usize)>, usize);

/// Runs `segment` in `dir`, each session limited to `memory` bytes when given.
#[cfg(test)]
fn ran(dir: &Path, segment: &Segment, memory: Option<u64>) -> Result<Ran, EngineError> {
    let database = RealDatabase::new(&dir.join("cache"));
    let inner = match memory {
        Some(memory) => {
            let limit = SessionLimit {
                memory,
                threads: NonZeroU32::MIN,
            };
            database.limited_to(limit).unwrap()
        }
        None => Box::new(database),
    };
    let recorded = Recorded {
        inner,
        appended: Appended::default(),
        open: Arc::new(()),
        most: Mutex::new(0),
    };
    run_segment(&recorded, &RealFileSystem, segment, &CancelToken::new())?;
    let (_, rows) = read_ipc(&segment.output.boundary.path);
    let most = *recorded.most.lock().unwrap();
    let appended = recorded.appended.lock().unwrap().clone();
    Ok((rows, appended, most))
}

#[test]
fn mg_req_0716_an_input_larger_than_its_share_is_read_from_its_file() {
    let dir = scratch();
    let (large, small) = (dir.join("large.arrow"), dir.join("small.arrow"));
    write(&large, 60);
    write(&small, 1);
    let inputs = vec![
        table("small", schema(), Transport::SharedMemory, &small),
        table("large", schema(), Transport::SharedMemory, &large),
    ];
    let out = dir.join("out.arrow");
    let output = table("out", schema(), Transport::SharedMemory, &out);
    let sql = "SELECT l.id, l.text FROM large l LEFT JOIN small s USING (id) \
               WHERE l.id % 7 = 0 OR s.id IS NOT NULL ORDER BY l.id";
    let segment = segment(sql, inputs, output);
    let size = RealFileSystem.entry(&large).unwrap().size;
    // Without a limit, and with one both inputs fit in, both are copied into memory.
    let (rows, appended, most) = ran(&dir, &segment, None).unwrap();
    assert!(rows.iter().map(RecordBatch::num_rows).sum::<usize>() > 80_000);
    assert_eq!(most, 1);
    let copied = |appended: &[(DatabaseLocation, usize)], location: &DatabaseLocation| {
        let at = appended.iter().filter(|(at, _)| at == location);
        at.map(|(_, rows)| rows).sum::<usize>()
    };
    let memory = DatabaseLocation::InMemory;
    assert_eq!(copied(&appended, &memory), 610_000);
    let (fitting, appended, _) = ran(&dir, &segment, Some(8 * size)).unwrap();
    assert_eq!(copied(&appended, &memory), 610_000);
    assert_eq!(fitting, rows);
    // The large one alone does not fit: it goes to a file, in a session of its own.
    let (limited, appended, most) = ran(&dir, &segment, Some(size - 1)).unwrap();
    assert_eq!(copied(&appended, &memory), 10_000);
    let file = DatabaseLocation::File(dir.join("out.arrow.input-1.duckdb"));
    assert_eq!(copied(&appended, &file), 600_000);
    assert_eq!(most, 1);
    assert_eq!(limited, rows);
    let left = RealFileSystem.list_dir(&dir).unwrap();
    assert_eq!(left, [large, out, small]);
    RealFileSystem.remove_dir_all(&dir).unwrap();
}

/// The files of the inputs go when the segment fails, before or after its session opens.
#[test]
fn mg_req_0716_a_failed_segment_leaves_no_input_file() {
    let dir = scratch();
    let source = dir.join("rows.arrow");
    write(&source, 20);
    // Less than the input, and enough for DuckDB to write it.
    let limit = Some(RealFileSystem.entry(&source).unwrap().size - 1);
    let out = dir.join("out.arrow");
    let of = |sql: &str, path: &Path| {
        let input = table("rows", schema(), Transport::SharedMemory, path);
        let output = table("out", schema(), Transport::SharedMemory, &out);
        segment(sql, vec![input], output)
    };
    let refused = of("SELECT nothing FROM rows", &source);
    let error = ran(&dir, &refused, limit).err().unwrap();
    assert!(matches!(error, EngineError::Sql { .. }), "{error}");
    let broken = dir.join("broken.arrow");
    let whole = RealFileSystem.read(&source).unwrap();
    RealFileSystem
        .write(&broken, &whole[..whole.len() / 2])
        .unwrap();
    let unread = of("SELECT * FROM rows", &broken);
    let error = ran(&dir, &unread, Some(8 << 20)).err().unwrap();
    assert!(matches!(error, EngineError::Boundary { .. }), "{error}");
    let left = RealFileSystem.list_dir(&dir).unwrap();
    assert_eq!(left, [broken, source]);
    RealFileSystem.remove_dir_all(&dir).unwrap();
}

/// Each input that goes to a file has one of its own.
#[test]
fn mg_req_0716_two_inputs_are_read_from_their_files() {
    let dir = scratch();
    let (one, two) = (dir.join("one.arrow"), dir.join("two.arrow"));
    write(&one, 20);
    write(&two, 30);
    let inputs = vec![
        table("one", schema(), Transport::SharedMemory, &one),
        table("two", schema(), Transport::SharedMemory, &two),
    ];
    let output = table(
        "out",
        schema(),
        Transport::SharedMemory,
        &dir.join("out.arrow"),
    );
    let sql = "SELECT count(*) AS id, 'one' AS text FROM one \
               UNION ALL SELECT count(*), 'two' FROM two ORDER BY id";
    let segment = segment(sql, inputs, output);
    let size = RealFileSystem.entry(&one).unwrap().size;
    let (rows, appended, _) = ran(&dir, &segment, Some(size - 1)).unwrap();
    let mut files: Vec<DatabaseLocation> = appended.into_iter().map(|(at, _)| at).collect();
    files.dedup();
    let file = |index| DatabaseLocation::File(dir.join(format!("out.arrow.input-{index}.duckdb")));
    files.sort_by_key(|at| *at == file(1));
    files.dedup();
    assert_eq!(files, [file(0), file(1)]);
    let counts = rows.iter().flat_map(|batch| {
        let counts = batch.column(0).as_any().downcast_ref::<Int64Array>();
        counts.unwrap().values().to_vec()
    });
    assert_eq!(counts.collect::<Vec<_>>(), [200_000, 300_000]);
    RealFileSystem.remove_dir_all(&dir).unwrap();
}
