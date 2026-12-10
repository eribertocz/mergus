//! The chunks of a load: each read, checked for a repeated key and committed to `__changes`
//! before the read moves on (MG-REQ-0412.3, MG-REQ-0415.2, MG-REQ-0418.1, MG-REQ-0518.3).

use std::collections::{BTreeSet, VecDeque};

use arrow::array::RecordBatch;
use arrow::datatypes::SchemaRef;
use arrow::error::ArrowError;
use arrow::row::OwnedRow;
use mergus_source::{Chunk, IncrementalReader};

use crate::UnclassifiedPii;
use crate::chunk_load::{Stores, TableLoad, append, rows_error, source_schema};
use crate::chunk_rows::{Current, count, stamped};
use crate::chunk_step::{Progress, Shape, Step, record_failed};
use crate::held::Detector;
use crate::load_error::LoadError;
use crate::pii::TablePii;
use crate::raw_rows::{Metadata, added_nullable, raw_schema};
use crate::unclassified::check_classified;
use crate::{CancelToken, RawError};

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
    current_rows: Option<&RecordBatch>,
    changes: &str,
    (prior, already): (Option<RecordBatch>, i64),
) -> Result<Progress, LoadError> {
    let load = step.load;
    let mut progress = start(load, already);
    let mut committed = step.resumed;
    let metadata = step.metadata();
    let mut first = true;
    let mut queue = VecDeque::new();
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
            let seen = &mut progress.seen;
            let shape = shape_of(load, &chunk, current_rows, prior.as_ref(), seen);
            progress.shape = shape.map_err(|error| rows_error(load, error))?;
        }
        let Some((source, schema, rows)) = &progress.shape else {
            reader.committed();
            continue;
        };
        if let Some(error) = repeated_key(load, rows, &mut progress.seen, &chunk)? {
            return Err(record_failed(stores, step, false, error.into()));
        }
        let appended = chunk_changes(load, rows, source, schema, &metadata, &chunk)
            .map_err(|error| rows_error(load, error))?;
        if appended.num_rows() > 0 {
            let version = append(stores.raw, changes, appended);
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

/// The next chunk to write: while `detector` waits for its sample, the chunks are read ahead
/// into `queue` until the sample is complete or the read ends, and only then given in order
/// (MG-REQ-0406.1). The read moves past a chunk read ahead, but nothing is written before the
/// detector decides, and an interrupted load resumes from what raw holds (MG-REQ-0418.2).
fn next_sampled(
    stores: &mut Stores<'_>,
    (reader, detector, queue): (
        &mut IncrementalReader<'_>,
        &mut Detector,
        &mut VecDeque<Chunk>,
    ),
    step: &Step<'_>,
    (committed, first): (bool, &mut bool),
) -> Result<Option<Chunk>, LoadError> {
    loop {
        if !detector.waiting()
            && let Some(chunk) = queue.pop_front()
        {
            return Ok(Some(chunk));
        }
        let Some(chunk) = next_chunk(stores, reader, step, committed, *first)? else {
            detector.decide();
            return Ok(queue.pop_front());
        };
        *first = false;
        if !detector.waiting() {
            return Ok(Some(chunk));
        }
        detector
            .observe(chunk.rows.iter().chain(&chunk.deleted))
            .map_err(|error| rows_error(step.load, error))?;
        let last = chunk.last;
        queue.push_back(chunk);
        if last || detector.complete() {
            detector.decide();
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
        raw_version: load.raw_version.clone(),
        read: already,
        seen: BTreeSet::new(),
    }
}

/// The repeated-key error of `chunk` when it holds a key already read by the load, or twice
/// (MG-REQ-0518.3); a table without `key` has none.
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
    let key = current
        .repeated(seen, &read)
        .map_err(|error| rows_error(load, error))?;
    Ok(key.map(|key| RawError::RepeatedKey {
        source_name: load.source.name.clone(),
        table: load.table.name.clone(),
        key,
    }))
}

/// The shape of the rows of `chunk`, or of the current table when it has none, with the keys
/// of `prior`, the rows a resumed load committed, added to `seen`.
fn shape_of(
    load: &TableLoad<'_>,
    chunk: &Chunk,
    current_rows: Option<&RecordBatch>,
    prior: Option<&RecordBatch>,
    seen: &mut BTreeSet<OwnedRow>,
) -> Result<Option<Shape>, ArrowError> {
    let Some(source) = source_schema(&chunk.rows, &chunk.deleted, current_rows) else {
        return Ok(None);
    };
    let source = added_nullable(source, current_rows);
    let schema = raw_schema(&source);
    let count = source.fields().len();
    let rows = Current::new(current_rows, &schema, count, &load.table.key)?;
    if let Some(prior) = prior {
        *seen = rows.keys_of(std::slice::from_ref(prior))?;
    }
    Ok(Some((source, schema, rows)))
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
