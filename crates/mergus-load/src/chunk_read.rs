//! The chunks of a load: each read, checked for a repeated key and kept as a part of the load
//! before the read moves on (MG-REQ-0412.3, MG-REQ-0415.2, MG-REQ-0469.2, MG-REQ-0518.3).

use std::collections::{BTreeSet, VecDeque};

use arrow::array::RecordBatch;
use arrow::datatypes::SchemaRef;
use arrow::error::ArrowError;
use arrow::row::OwnedRow;
use mergus_adapter::RowFilter;
use mergus_ports::CancelToken;
use mergus_source::{Chunk, IncrementalReader};

use crate::chunk_load::{Stores, TableLoad, rows_error, source_schema};
use crate::chunk_rows::{Current, count, stamped};
use crate::chunk_step::{Progress, Shape, Step};
use crate::held::Detector;
use crate::load_error::LoadError;
use crate::pii::TablePii;
use crate::raw_reads::{read as read_back, rows_at};
use crate::raw_rows::{Keys, Metadata, added_nullable, conform_added, holds, raw_schema};
use crate::unclassified::check_classified;
use crate::{RawError, UnclassifiedPii};

/// Reads every chunk of `reader`, keeping what each changes as a part of the load of `step` before
/// the read moves on (MG-REQ-0469.2). A key read twice in the load, across all its chunks and
/// those of the parts it goes on from, fails it with `MG-0504` (MG-REQ-0518.3). The columns
/// `detector` samples are decided before the first part is written, and those it flags are
/// removed from every chunk (MG-REQ-0406.1).
pub(crate) fn read_chunks(
    stores: &mut Stores<'_>,
    (reader, pii, detector): (&mut IncrementalReader<'_>, &TablePii<'_>, &mut Detector),
    step: &Step<'_>,
    (columns, current): (Option<&RecordBatch>, &str),
) -> Result<Progress, LoadError> {
    let load = step.load;
    let mut progress = start(step);
    let kept = Kept::of(step)?;
    let metadata = step.metadata();
    let (mut first, mut queue) = (true, Ahead::default());
    loop {
        let read = (&mut *reader, &mut *detector, &mut queue);
        let Some(chunk) = next_sampled(stores, read, step, &mut first)? else {
            // The rows of the parts are all there is, once the source gives no more.
            if progress.shape.is_none() && kept.columns.is_some() {
                progress.shape = shape_of(&nothing(), kept.columns.as_ref(), columns);
                progress.held = is_held(progress.shape.as_ref(), columns);
            }
            return Ok(progress);
        };
        // MG-REQ-1031 and MG-REQ-0406: between reading and writing what was read.
        let chunk = stripped(pii, detector, chunk).map_err(|error| rows_error(load, error))?;
        // INV-07 asserted before anything of the chunk is written (MG-REQ-0146).
        classified(detector, &chunk)?;
        let count = rows_in(&chunk);
        progress.read += count;
        if progress.shape.is_none() {
            progress.shape = shape_of(&chunk, kept.columns.as_ref(), columns);
            progress.held = is_held(progress.shape.as_ref(), columns);
            progress.seen = keys_of(load, progress.shape.as_ref(), kept.last.as_ref())
                .map_err(|error| rows_error(load, error))?;
        }
        let Some((source, schema)) = &progress.shape else {
            reader.committed();
            continue;
        };
        let held = columns.map(|_| current);
        let rows = matched(stores, load, (source, schema), held, &chunk)?;
        if let Some(error) = repeated_key(load, &rows, &mut progress.seen, &chunk)? {
            return Err(error.into());
        }
        let changed = chunk_changes(load, &rows, source, schema, &metadata, &chunk)
            .map_err(|error| rows_error(load, error))?;
        let part = (count, chunk.end.as_ref());
        let added = step
            .parts
            .borrow_mut()
            .add(&changed, part, &detector.decided());
        added.map_err(LoadError::Parts)?;
        reader.committed();
    }
}

/// What the parts that a load goes on from say.
struct Kept {
    /// The columns of their rows, as a batch without rows.
    columns: Option<RecordBatch>,
    /// The key read last.
    last: Option<RecordBatch>,
}

impl Kept {
    /// What the parts of `step` say.
    fn of(step: &Step<'_>) -> Result<Self, LoadError> {
        let parts = step.parts.borrow();
        Ok(Self {
            columns: parts.columns().map_err(LoadError::Parts)?,
            last: parts.last(),
        })
    }
}

/// A chunk without a row.
fn nothing() -> Chunk {
    Chunk {
        rows: Vec::new(),
        deleted: Vec::new(),
        end: None,
        last: true,
    }
}

/// Checks that no batch of `chunk` holds a column `detector` flagged or has not decided.
fn classified(detector: &Detector, chunk: &Chunk) -> Result<(), UnclassifiedPii> {
    let unclassified = detector.unclassified();
    chunk
        .rows
        .iter()
        .chain(&chunk.deleted)
        .try_for_each(|batch| check_classified(detector.table(), &unclassified, &batch.schema()))
}

/// The most chunks held while the detector waits for its sample.
const AHEAD: usize = 4;

/// The chunks read ahead of the detector's decision, and whether they became more than
/// [`AHEAD`] and are read again.
type Ahead = (VecDeque<Chunk>, bool);

/// The next chunk to write: while `detector` waits for its sample, the chunks are read ahead
/// into `queue` until the sample is complete or the read ends, and only then given in order
/// (MG-REQ-0406.1). The read moves past a chunk read ahead, but nothing is written before the
/// detector decides, and an interrupted load goes on from its parts (MG-REQ-0469.2).
fn next_sampled(
    stores: &Stores<'_>,
    (reader, detector, queue): (&mut IncrementalReader<'_>, &mut Detector, &mut Ahead),
    step: &Step<'_>,
    first: &mut bool,
) -> Result<Option<Chunk>, LoadError> {
    loop {
        if !detector.waiting()
            && let Some(chunk) = queue.0.pop_front()
        {
            return Ok(Some(chunk));
        }
        let Some(chunk) = next_chunk(stores, reader, *first)? else {
            detector.decide();
            return Ok(queue.0.pop_front());
        };
        *first = false;
        if !detector.waiting() {
            return Ok(Some(chunk));
        }
        detector
            .observe(chunk.rows.iter().chain(&chunk.deleted))
            .map_err(|error| rows_error(step.load, error))?;
        let last = chunk.last;
        // MG-REQ-0460.1: a sample that takes many chunks holds none of them, which are read
        // again once the detector decides.
        queue.1 |= queue.0.len() == AHEAD;
        if queue.1 {
            queue.0.clear();
        } else {
            queue.0.push_back(chunk);
        }
        if last || detector.complete() {
            detector.decide();
            if queue.1 {
                reader.restart();
            }
            // MG-REQ-0406.6: before anything of the table is written.
            if let Some(error) = detector.required_flagged() {
                return Err(error.into());
            }
        } else {
            reader.committed();
        }
    }
}

/// The rows of `chunk`, deletes included.
fn rows_in(chunk: &Chunk) -> i64 {
    chunk.rows.iter().chain(&chunk.deleted).map(count).sum()
}

/// `chunk` with the decisions of `pii` applied, without the columns `detector` flagged by
/// their sample.
fn stripped(pii: &TablePii<'_>, detector: &Detector, chunk: Chunk) -> Result<Chunk, ArrowError> {
    let chunk = pii.chunk(chunk)?;
    let strip = |batches: &[RecordBatch]| -> Result<Vec<RecordBatch>, ArrowError> {
        batches.iter().map(|batch| detector.strip(batch)).collect()
    };
    Ok(Chunk {
        rows: strip(&chunk.rows)?,
        deleted: strip(&chunk.deleted)?,
        end: chunk.end,
        last: chunk.last,
    })
}

/// The next chunk of `reader`, `None` after the last. Before a chunk after the `first`, fails
/// with [`LoadError::Cancelled`] when the run's token is set, leaving its parts for the next load
/// to go on from (MG-REQ-0469.2).
fn next_chunk(
    stores: &Stores<'_>,
    reader: &mut IncrementalReader<'_>,
    first: bool,
) -> Result<Option<Chunk>, LoadError> {
    if !first && stores.cancel.is_some_and(CancelToken::is_cancelled) {
        return Err(LoadError::Cancelled);
    }
    Ok(reader.next_chunk()?)
}

/// The progress of the load of `step` before its first chunk: the rows its parts were read from
/// count as read (MG-REQ-0514).
fn start(step: &Step<'_>) -> Progress {
    let parts = step.parts.borrow();
    Progress {
        shape: None,
        held: false,
        read: parts.begun().map_or(0, |begun| begun.read),
        seen: BTreeSet::new(),
    }
}

/// The repeated-key error of `chunk` when it holds a key twice, or one of `seen`, the keys of
/// the chunk before it (MG-REQ-0518.3); a table without `key` has none. Then `seen` holds the
/// keys of `chunk`: a later chunk starts after the largest of them.
fn repeated_key(
    load: &TableLoad<'_>,
    current: &Current,
    seen: &mut BTreeSet<OwnedRow>,
    chunk: &Chunk,
) -> Result<Option<RawError>, RawError> {
    if load.table.key.is_empty() {
        return Ok(None);
    }
    let read: Vec<RecordBatch> = chunk.rows.iter().chain(&chunk.deleted).cloned().collect();
    let failed = |error| rows_error(load, error);
    let key = current.repeated(seen, &read).map_err(failed)?;
    *seen = current.keys.set(&read).map_err(failed)?;
    Ok(key.map(|key| RawError::RepeatedKey {
        source_name: load.source.name.clone(),
        table: load.table.name.clone(),
        key,
    }))
}

/// The shape of the rows of `chunk`; when it has none, that of the parts of the load, whose
/// columns are `kept`, so that they are still written, else of the current table, whose columns
/// are `current`.
fn shape_of(
    chunk: &Chunk,
    kept: Option<&RecordBatch>,
    current: Option<&RecordBatch>,
) -> Option<Shape> {
    let source = source_schema(&chunk.rows, &chunk.deleted, kept.or(current))?;
    let source = added_nullable(source, current);
    let schema = raw_schema(&source);
    Some((source, schema))
}

/// Whether the current table, whose columns are `current`, holds every column of `shape` with
/// its type: a load of no changed row then has nothing to write.
fn is_held(shape: Option<&Shape>, current: Option<&RecordBatch>) -> bool {
    let (Some((_, schema)), Some(current)) = (shape, current) else {
        return false;
    };
    holds(&current.schema(), schema)
}

/// The key of `last`, the last one the parts of the load were read up to, in the form of the keys of the
/// rows of `shape`.
fn keys_of(
    load: &TableLoad<'_>,
    shape: Option<&Shape>,
    last: Option<&RecordBatch>,
) -> Result<BTreeSet<OwnedRow>, ArrowError> {
    match (shape, last) {
        (Some((_, schema)), Some(last)) => {
            Keys::new(schema, &load.table.key)?.set(std::slice::from_ref(last))
        }
        _ => Ok(BTreeSet::new()),
    }
}

/// The rows of the current table `current` whose key is in `chunk`, none for a table without
/// `key` or before its first commit (MG-REQ-0460).
fn matched(
    stores: &Stores<'_>,
    load: &TableLoad<'_>,
    (source, schema): (&SchemaRef, &SchemaRef),
    current: Option<&str>,
    chunk: &Chunk,
) -> Result<Current, RawError> {
    let failed = |error| rows_error(load, error);
    let key = &load.table.key;
    let mut rows = Vec::new();
    if let Some(current) = current.filter(|_| !key.is_empty()) {
        let keys = Keys::new(schema, key).map_err(failed)?;
        let read = chunk.rows.iter().chain(&chunk.deleted);
        let keys = keys.batch(read).map_err(failed)?;
        if keys.num_rows() != 0 {
            let version = load.version.as_ref();
            let keys = RowFilter::Keys(keys);
            let found = rows_at(stores.store, current, version, Some(&keys))?;
            for batch in found.into_iter().flatten() {
                rows.push(conform_added(&read_back(batch)?, schema).map_err(failed)?);
            }
        }
    }
    let rows = arrow::compute::concat_batches(schema, &rows).map_err(failed)?;
    Current::new(&rows, schema, source.fields().len(), key).map_err(failed)
}

/// The rows a chunk appends to `__changes`: for a keyed table, its rows that are not the
/// current row of their key (MG-REQ-0412.3) and its deleted rows whose key is current, as
/// deletes (MG-REQ-0415.2); for a table without `key`, every row read.
fn chunk_changes(
    load: &TableLoad<'_>,
    current: &Current,
    source: &SchemaRef,
    schema: &SchemaRef,
    metadata: &Metadata,
    chunk: &Chunk,
) -> Result<RecordBatch, ArrowError> {
    let rows = stamped(&chunk.rows, source, schema, metadata, false)?;
    let deleted = stamped(&chunk.deleted, source, schema, metadata, true)?;
    if load.table.key.is_empty() {
        return arrow::compute::concat_batches(schema, &[rows, deleted]);
    }
    let rows = current.changed(&rows)?;
    let deleted = current.present(&deleted)?;
    arrow::compute::concat_batches(schema, &[rows, deleted])
}
