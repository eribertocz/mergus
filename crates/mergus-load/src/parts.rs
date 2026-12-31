//! What a load read and is not in the store yet (MG-REQ-0469): files of the work folder, one
//! folder for each table, that a load of a table with `key`, or of files, goes on from after an
//! interruption. A part counts once `load.json` says so, written whole or not at all; losing the
//! folder only makes the load begin again.

use std::fmt::Write as _;
use std::io::{Cursor, Read, Seek, SeekFrom, Take};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use arrow::array::{RecordBatch, RecordBatchReader};
use arrow::datatypes::SchemaRef;
use arrow::error::ArrowError;
use arrow::ipc::reader::StreamReader;
use arrow::ipc::writer::StreamWriter;
use mergus_adapter::BatchStream;
use mergus_contracts::hash::sha256_hex;
use mergus_ports::{FileSystem, Message, PortError, SeekRead};
use mergus_project::Source;
use mergus_security::PiiKey;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::chunk_rows::count;
use crate::raw_rows::{conform_added, holds};

/// The folder of the work folder that holds what the loads read, one folder for each
/// environment in it (MG-REQ-0540).
pub const LOADS_FOLDER: &str = "loads";

/// What a load knows of itself, `load.json` in the folder of its table.
const LOAD: &str = "load.json";
/// The rows of its parts, one Arrow stream after another.
const ROWS: &str = "rows.arrow";

/// Where the loads of one environment keep what they read until it is in the store.
#[derive(Clone, Copy)]
pub struct PartFiles<'a> {
    /// The file system.
    pub files: &'a dyn FileSystem,
    /// The folder of the environment inside [`LOADS_FOLDER`] of the work folder.
    pub folder: &'a Path,
}

/// An unfinished load, as its `load.json` says it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Begun {
    /// Its load id.
    pub(crate) load_id: String,
    /// Its `_extracted_at`, in microseconds since the epoch.
    pub(crate) extracted_at: i64,
    /// The hash of what its declaration reads (MG-REQ-0469.4).
    pub(crate) what: String,
    /// The hash of the columns its source had.
    pub(crate) columns: String,
    /// The last load of the table that ended well when it began; one that ended since makes it
    /// begin again.
    pub(crate) after: Option<String>,
    /// The largest incremental value of the source when it began (MG-REQ-0465).
    pub(crate) bound: Option<String>,
    /// What the PII detector decided of each column it checked, before the first part: the kind
    /// of one it flagged, `None` for one that passed.
    pub(crate) decided: Vec<(String, Option<String>)>,
    /// The rows it read (MG-REQ-0514).
    pub(crate) read: i64,
    /// The bytes of [`ROWS`] its parts take.
    pub(crate) length: u64,
    /// The key read last, an Arrow stream in hexadecimal.
    pub(crate) last: Option<String>,
    /// The files read, in the order they were (MG-REQ-0453.4).
    pub(crate) files: Vec<FilePart>,
}

/// The rows of one file, a part of the load of a file table.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct FilePart {
    /// The file, relative to the location.
    pub(crate) path: String,
    /// The SHA-256 of the bytes that were read.
    pub(crate) hash: String,
    /// How many rows it gave.
    pub(crate) rows: i64,
    /// Where its rows begin in [`ROWS`].
    pub(crate) from: u64,
    /// Where they end.
    pub(crate) to: u64,
}

/// The parts of the load of one table.
pub(crate) struct Parts<'a> {
    files: &'a dyn FileSystem,
    folder: PathBuf,
    begun: Option<Begun>,
}

/// The hash of what the declaration of `table` of `source` reads: the place of the source, the
/// options and the `[pii]` decisions of the table, and the key of its pseudonyms by one of them.
/// How much is asked of the source at once, and when, changes nothing of it.
pub(crate) fn what_is_read(source: &Source, table: &str, pii_key: Option<&PiiKey>) -> String {
    const HOW: [&str; 7] = [
        "load",
        "max_connections",
        "pii",
        "query_timeout",
        "retention",
        "tables",
        "window",
    ];
    let file = &source.file.value;
    let mut place = file.as_object().cloned().unwrap_or_default();
    place.retain(|option, _| !HOW.contains(&option.as_str()));
    let options = file.pointer("/tables").and_then(|tables| tables.get(table));
    let own = format!("{table}.");
    let decided = file.get("pii").and_then(Value::as_object);
    let decided: Vec<_> = decided
        .into_iter()
        .flatten()
        .filter(|(column, _)| column.starts_with(&own))
        .collect();
    let key = pii_key.map(|key| (key.masks(), key.pseudonym(None, Some("mergus"))));
    let what = json!({ "place": place, "table": options, "pii": decided, "key": key });
    sha256_hex(what.to_string().as_bytes())
}

/// The name of the folder of `table` of `source`: no name of a table is one of a file on every
/// system.
fn folder_name(source: &str, table: &str) -> String {
    let mut name = sha256_hex(format!("{source}\n{table}").as_bytes());
    name.truncate(32);
    name
}

/// An Arrow failure on a part.
fn arrow(error: ArrowError) -> PortError {
    PortError::Failed(Message::said(error))
}

/// `rows` as an Arrow stream.
fn stream(rows: &RecordBatch) -> Result<Vec<u8>, PortError> {
    let mut bytes = Vec::new();
    let mut writer = StreamWriter::try_new(&mut bytes, &rows.schema()).map_err(arrow)?;
    writer.write(rows).map_err(arrow)?;
    writer.finish().map_err(arrow)?;
    drop(writer);
    Ok(bytes)
}

/// `bytes` in hexadecimal.
fn hexadecimal(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        // Writing to a `String` cannot fail.
        let _ = write!(text, "{byte:02x}");
    }
    text
}

/// The bytes that `text` is the hexadecimal of; `None` when it is not one.
fn bytes_of(text: &str) -> Option<Vec<u8>> {
    let digits = text.as_bytes().chunks(2);
    digits
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect()
}

impl<'a> Parts<'a> {
    /// The parts of `table` of `source` that an unfinished load left in `kept`; none when there
    /// is no such load, or what it says of itself cannot be read (MG-REQ-0469.4).
    pub(crate) fn open(kept: PartFiles<'a>, source: &str, table: &str) -> Self {
        let folder = kept.folder.join(folder_name(source, table));
        let begun = kept.files.read(&folder.join(LOAD)).ok();
        Self {
            begun: begun.and_then(|bytes| serde_json::from_slice(&bytes).ok()),
            files: kept.files,
            folder,
        }
    }

    /// The unfinished load, once it is known to be one of `what` that no load of the table
    /// followed: `after` is the last one that ended well. Any other is deleted.
    pub(crate) fn resumed(
        &mut self,
        what: &str,
        after: Option<&str>,
    ) -> Result<Option<&Begun>, PortError> {
        let goes_on = |begun: &Begun| begun.what == what && begun.after.as_deref() == after;
        if !self.begun.as_ref().is_some_and(goes_on) {
            self.clear()?;
        }
        Ok(self.begun.as_ref())
    }

    /// The unfinished load.
    pub(crate) fn begun(&self) -> Option<&Begun> {
        self.begun.as_ref()
    }

    /// Starts the parts of `load`, in place of any other.
    pub(crate) fn begin(&mut self, load: Begun) -> Result<(), PortError> {
        self.clear()?;
        if let Some(environment) = self.folder.parent() {
            self.files.create_dir_all(environment)?;
        }
        self.files.create_private_dir(&self.folder)?;
        self.say(load)
    }

    /// Writes `load` whole in place of what `load.json` said.
    fn say(&mut self, load: Begun) -> Result<(), PortError> {
        let bytes =
            serde_json::to_vec(&load).map_err(|error| PortError::Failed(Message::said(error)))?;
        let next = self.folder.join("load.json.new");
        self.files.write(&next, &bytes)?;
        self.files.rename(&next, &self.folder.join(LOAD))?;
        self.begun = Some(load);
        Ok(())
    }

    /// Adds a part of `read` rows read: `rows`, what it changes, up to the key `last`, a batch
    /// of one row. The load is then one of `decided`.
    pub(crate) fn add(
        &mut self,
        rows: &RecordBatch,
        (read, last): (i64, Option<&RecordBatch>),
        decided: &[(String, Option<String>)],
    ) -> Result<(), PortError> {
        let mut load = self.begun.clone().unwrap_or_default();
        load.read += read;
        load.decided = decided.to_vec();
        if let Some(last) = last {
            load.last = Some(hexadecimal(&stream(last)?));
        }
        if rows.num_rows() > 0 {
            load.length = self.append(load.length, rows)?;
        }
        self.say(load)
    }

    /// Adds the part of the file `path` whose bytes have the hash `hash`: its `rows`.
    pub(crate) fn add_file(
        &mut self,
        (path, hash): (&str, &str),
        rows: &RecordBatch,
    ) -> Result<(), PortError> {
        let mut load = self.begun.clone().unwrap_or_default();
        let from = load.length;
        load.length = self.append(from, rows)?;
        load.files.retain(|part| part.path != path);
        load.files.push(FilePart {
            path: path.to_owned(),
            hash: hash.to_owned(),
            rows: count(rows),
            from,
            to: load.length,
        });
        self.say(load)
    }

    /// Writes `rows` after the first `length` bytes of the rows; returns where they end.
    fn append(&self, length: u64, rows: &RecordBatch) -> Result<u64, PortError> {
        let bytes = stream(rows)?;
        self.files.append(&self.folder.join(ROWS), length, &bytes)?;
        Ok(length.saturating_add(u64::try_from(bytes.len()).unwrap_or(u64::MAX)))
    }

    /// The key read last, a batch of one row.
    pub(crate) fn last(&self) -> Option<RecordBatch> {
        let last = self.begun.as_ref()?.last.as_deref()?;
        let mut reader = StreamReader::try_new(Cursor::new(bytes_of(last)?), None).ok()?;
        reader.next()?.ok()
    }

    /// Whether no part holds a row.
    pub(crate) fn is_empty(&self) -> bool {
        self.begun.as_ref().is_none_or(|load| load.length == 0)
    }

    /// The columns of the rows of the first part; `None` when no part holds a row.
    pub(crate) fn columns(&self) -> Result<Option<RecordBatch>, PortError> {
        if self.is_empty() {
            return Ok(None);
        }
        let rows = StreamReader::try_new(self.at(0, u64::MAX)?, None).map_err(arrow)?;
        Ok(Some(RecordBatch::new_empty(rows.schema())))
    }

    /// The rows of every part, in the order they were read, with the columns of `schema`: one
    /// that a part does not have is NULL in it.
    pub(crate) fn rows(&self, schema: &SchemaRef) -> Result<BatchStream, PortError> {
        let length = self.begun.as_ref().map_or(0, |load| load.length);
        Ok(Box::new(Rows {
            schema: Arc::clone(schema),
            source: (length > 0)
                .then(|| self.at(0, length).map(Shared::new))
                .transpose()?,
            reader: None,
        }))
    }

    /// The part of the file `path`, when its bytes are still those of `hash` and each of its
    /// columns is one of `schema`, with its type.
    pub(crate) fn file(
        &self,
        (path, hash): (&str, &str),
        schema: &SchemaRef,
    ) -> Result<Option<&FilePart>, PortError> {
        let mut parts = self.begun.iter().flat_map(|load| &load.files);
        let Some(part) = parts.find(|part| part.path == path && part.hash == hash) else {
            return Ok(None);
        };
        let columns = self.part(part)?.schema();
        Ok(holds(schema, &columns).then_some(part))
    }

    /// The rows of the part of the file `path`, as they were written; none without one.
    pub(crate) fn rows_of(&self, path: &str) -> Result<Vec<RecordBatch>, PortError> {
        let mut parts = self.begun.iter().flat_map(|load| &load.files);
        match parts.find(|part| part.path == path) {
            Some(part) => self.part(part)?.collect::<Result<_, _>>().map_err(arrow),
            None => Ok(Vec::new()),
        }
    }

    /// The rows of `part`, as they are read.
    fn part(&self, part: &FilePart) -> Result<StreamReader<Take<Box<dyn SeekRead>>>, PortError> {
        StreamReader::try_new(self.at(part.from, part.to)?, None).map_err(arrow)
    }

    /// The bytes of the rows from `from` to `to`.
    fn at(&self, from: u64, to: u64) -> Result<Take<Box<dyn SeekRead>>, PortError> {
        let mut rows = self.files.open(&self.folder.join(ROWS))?;
        rows.seek(SeekFrom::Start(from))
            .map_err(|error| PortError::Failed(Message::said(error)))?;
        Ok(rows.take(to.saturating_sub(from)))
    }

    /// Deletes the parts: their load is in the store, or begins again (MG-REQ-0469.4).
    pub(crate) fn clear(&mut self) -> Result<(), PortError> {
        self.begun = None;
        remove(self.files, &self.folder)
    }
}

/// Deletes the folder `folder` with what it holds, when it exists.
fn remove(files: &dyn FileSystem, folder: &Path) -> Result<(), PortError> {
    match files.exists(folder)? {
        true => files.remove_dir_all(folder),
        false => Ok(()),
    }
}

/// The bytes of several Arrow streams, which one reader after another reads.
#[derive(Clone)]
struct Shared(Arc<Mutex<Take<Box<dyn SeekRead>>>>);

impl Shared {
    fn new(bytes: Take<Box<dyn SeekRead>>) -> Self {
        Self(Arc::new(Mutex::new(bytes)))
    }

    /// What is left to read; a reader that panicked leaves it where it was.
    fn left(&self) -> MutexGuard<'_, Take<Box<dyn SeekRead>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Read for Shared {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.left().read(buffer)
    }
}

/// The rows of several Arrow streams, one after another in one file.
struct Rows {
    schema: SchemaRef,
    /// The streams; `None` once nothing is left to read.
    source: Option<Shared>,
    /// The one being read.
    reader: Option<StreamReader<Shared>>,
}

impl Rows {
    /// The next batch; the reader of a stream is made when the one before it ends.
    fn read(&mut self) -> Result<Option<RecordBatch>, ArrowError> {
        loop {
            if let Some(reader) = &mut self.reader
                && let Some(batch) = reader.next()
            {
                return conform_added(&batch?, &self.schema).map(Some);
            }
            self.reader = None;
            match &self.source {
                Some(source) if source.left().limit() > 0 => {
                    self.reader = Some(StreamReader::try_new(source.clone(), None)?);
                }
                _ => return Ok(None),
            }
        }
    }
}

impl Iterator for Rows {
    type Item = Result<RecordBatch, ArrowError>;

    fn next(&mut self) -> Option<Self::Item> {
        let read = self.read();
        if read.is_err() {
            // Nothing follows a stream that cannot be read.
            (self.source, self.reader) = (None, None);
        }
        read.transpose()
    }
}

impl RecordBatchReader for Rows {
    fn schema(&self) -> SchemaRef {
        Arc::clone(&self.schema)
    }
}

/// Deletes what an unfinished load of `table` of `source` read, in every environment of `loads`,
/// the folder [`LOADS_FOLDER`] of a work folder: the table changed otherwise than by a load.
///
/// # Errors
///
/// Fails with the [`PortError`] of a folder that cannot be listed or deleted.
pub fn forget_parts(
    files: &dyn FileSystem,
    loads: &Path,
    (source, table): (&str, &str),
) -> Result<(), PortError> {
    for environment in environments(files, loads)? {
        remove(files, &environment.join(folder_name(source, table)))?;
    }
    Ok(())
}

/// Deletes what unfinished loads read of tables that are not among `declared`, each a source
/// and its table, in every environment of `loads` (MG-REQ-0469.4).
///
/// # Errors
///
/// Fails with the [`PortError`] of a folder that cannot be listed or deleted.
pub fn prune_parts(
    files: &dyn FileSystem,
    loads: &Path,
    declared: &[(String, String)],
) -> Result<(), PortError> {
    let kept: Vec<String> = declared
        .iter()
        .map(|(source, table)| folder_name(source, table))
        .collect();
    for environment in environments(files, loads)? {
        for folder in files.list_dir(&environment)? {
            let name = folder.file_name().and_then(|name| name.to_str());
            if name.is_some_and(|name| !kept.iter().any(|kept| kept == name)) {
                remove(files, &folder)?;
            }
        }
    }
    Ok(())
}

/// The folder of each environment in `loads`; none before a load wrote there.
fn environments(files: &dyn FileSystem, loads: &Path) -> Result<Vec<PathBuf>, PortError> {
    match files.exists(loads)? {
        true => files.list_dir(loads),
        false => Ok(Vec::new()),
    }
}
