//! The chunks of a load: each read, checked for a repeated key and committed to `__changes`
//! before the read moves on (MG-REQ-0412.3, MG-REQ-0415.2, MG-REQ-0418.1, MG-REQ-0518.3).

use std::collections::{BTreeSet, VecDeque};

use arrow::array::{RecordBatch, RecordBatchIterator};
use arrow::datatypes::SchemaRef;
use arrow::error::ArrowError;
use arrow::row::OwnedRow;
use mergus_adapter::{RowFilter, VersionRef, WriteMode};
use mergus_ports::CancelToken;
use mergus_source::{Chunk, IncrementalReader};

use crate::RawError;
use crate::UnclassifiedPii;
use crate::chunk_bound;
use crate::chunk_load::{Stores, TableLoad, rows_error, source_schema};
use crate::chunk_rows::{Current, count, stamped};
use crate::chunk_step::{Progress, Shape, Step, record_failed};
use crate::held::Detector;
use crate::load_error::LoadError;
use crate::pii::TablePii;
use crate::raw_reads::{read as read_back, rows_at};
use crate::raw_rows::{Keys, Metadata, added_nullable, conform_added, holds, raw_schema};
use crate::unclassified::check_classified;

/// Reads every chunk of `reader`, appending and committing what each changes to `changes`
/// before the read moves on (MG-REQ-0418.1). A key read twice in the load, across all its
/// chunks and those committed before a resume, fails it with `MG-0504`, recorded `failed`
/// even after commits, so readers ignore its chunks (MG-REQ-0518.3). The columns `detector`
/// samples are decided before the first chunk is written, and those it flags are removed from
/// every chunk (MG-REQ-0406.1).
pub(crate) fn read_chunks(
    stores: &mut Stores<'_>,
    (reader, pii, detector): (&mut IncrementalReader<'_>, &TablePii<'_>, &mut Detector),
    step: &Step<'_>,
    (columns, changes, current): (Option<&RecordBatch>, &str, &str),
    (last, already): (Option<RecordBatch>, i64),
) -> Result<Progress, LoadError> {
    let load = step.load;
    let (mut progress, mut committed) = (start(load, already), step.resumed);
    let metadata = step.metadata();
    let (mut first, mut queue) = (true, Ahead::default());
    loop {
        let read = (&mut *reader, &mut *detector, &mut queue);
        let Some(chunk) = next_sampled(stores, read, step, (committed, &mut first))? else {
            return Ok(progress);
        };
        // MG-REQ-1031 and MG-REQ-0406: between reading and writing raw.
        let chunk = stripped(pii, detector, chunk).map_err(|error| rows_error(load, error))?;
        // INV-07 asserted before anything of the chunk is written (MG-REQ-0146).
        classified(detector, &chunk)
            .map_err(|error| record_failed(stores, step, committed, error.into()))?;
        progress.read += rows_in(&chunk);
        if progress.shape.is_none() {
            progress.shape = shape_of(&chunk, last.as_ref(), columns);
            progress.held = is_held(progress.shape.as_ref(), columns);
            progress.seen = keys_of(load, progress.shape.as_ref(), last.as_ref())
                .map_err(|error| rows_error(load, error))?;
        }
        let Some((source, schema)) = &progress.shape else {
            reader.committed();
            continue;
        };
        let held = columns.map(|_| current);
        let rows = matched(stores, load, (source, schema), held, &chunk)
            .map_err(|error| record_failed(stores, step, committed, error.into()))?;
        if let Some(error) = repeated_key(load, &rows, &mut progress.seen, &chunk)? {
            return Err(record_failed(stores, step, false, error.into()));
        }
        let appended = chunk_changes(load, &rows, source, schema, &metadata, &chunk)
            .map_err(|error| rows_error(load, error))?;
        if appended.num_rows() > 0 {
            let version = append(stores, step, (changes, committed), &progress, appended);
            let version =
                version.map_err(|error| record_failed(stores, step, committed, error.into()))?;
            progress.raw_version = Some(version);
            committed = true;
        }
        reader.committed();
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
/// detector decides, and an interrupted load resumes from what raw holds (MG-REQ-0418.2).
fn next_sampled(
    stores: &mut Stores<'_>,
    (reader, detector, queue): (&mut IncrementalReader<'_>, &mut Detector, &mut Ahead),
    step: &Step<'_>,
    (committed, first): (bool, &mut bool),
) -> Result<Option<Chunk>, LoadError> {
    loop {
        if !detector.waiting()
            && let Some(chunk) = queue.0.pop_front()
        {
            return Ok(Some(chunk));
        }
        let Some(chunk) = next_chunk(stores, reader, step, committed, *first)? else {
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
                return Err(record_failed(stores, step, committed, error.into()));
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
        last: chunk.last,
    })
}

/// The next chunk of `reader`, `None` after the last. Before a chunk after the `first`, fails
/// with [`LoadError::Cancelled`] when the run's token is set, leaving the chunks committed for
/// the next load to resume (MG-REQ-0418.2).
fn next_chunk(
    stores: &mut Stores<'_>,
    reader: &mut IncrementalReader<'_>,
    step: &Step<'_>,
    committed: bool,
    first: bool,
) -> Result<Option<Chunk>, LoadError> {
    if !first && stores.cancel.is_some_and(CancelToken::is_cancelled) {
        return Err(LoadError::Cancelled);
    }
    reader
        .next_chunk()
        .map_err(|error| record_failed(stores, step, committed, error.into()))
}

/// The progress of a load before its first chunk: `already`, the rows a resumed load read
/// before it was interrupted, count as read.
fn start(load: &TableLoad<'_>, already: i64) -> Progress {
    Progress {
        shape: None,
        held: false,
        raw_version: load.raw_version.clone(),
        read: already,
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

/// The shape of the rows of `chunk`; when it has none, that of the rows a resumed load
/// committed, of which `last` is one, so that its last commit still writes them
/// (MG-REQ-0418.1), else of the current table, whose columns are `current`.
fn shape_of(
    chunk: &Chunk,
    last: Option<&RecordBatch>,
    current: Option<&RecordBatch>,
) -> Option<Shape> {
    let source = source_schema(&chunk.rows, &chunk.deleted, last.or(current))?;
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

/// The key of `last`, the last row a resumed load committed, in the form of the keys of the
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
            let version = load.raw_version.as_ref();
            let keys = RowFilter::Keys(keys);
            let found = rows_at(stores.raw, current, version, Some(&keys))?;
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

/// Appends `rows` of the load of `step` to `table` and commits; the first ones, when nothing of
/// the load is `committed`, with its bound (MG-REQ-0465.1).
fn append(
    stores: &mut Stores<'_>,
    step: &Step<'_>,
    (table, committed): (&str, bool),
    progress: &Progress,
    rows: RecordBatch,
) -> Result<VersionRef, RawError> {
    let schema = rows.schema();
    let rows = Box::new(RecordBatchIterator::new([Ok(rows)], schema));
    stores.raw.write(table, WriteMode::Append, rows)?;
    if !committed {
        chunk_bound::write(stores.raw, progress.raw_version.as_ref(), step)?;
    }
    Ok(stores.raw.commit()?)
}
