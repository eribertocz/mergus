//! The last commit of a load by chunks (MG-REQ-0418.1): the deletes a due `compare` found and
//! the current rows whose keys the load touched, both read back from raw as they are written
//! (MG-REQ-0460.4).

use std::sync::Arc;

use arrow::array::{BooleanArray, RecordBatch, RecordBatchReader};
use arrow::compute::{concat_batches, filter_record_batch};
use arrow::datatypes::{Field, Schema, SchemaRef};
use arrow::error::ArrowError;
use mergus_adapter::{BatchStream, RowFilter, VersionRef, WriteMode};
use mergus_ports::ResultColumn;
use mergus_source::{Comparison, Found, IncrementalReader, LateRows};

use crate::RawError;
use crate::chunk_bound;
use crate::chunk_load::{Stores, rows_error};
use crate::chunk_rows::{deleted_flags, load_ids, stamped};
use crate::chunk_step::Step;
use crate::file_rows::duckdb_type;
use crate::load_error::LoadError;
use crate::raw_reads::{of_load, read, rows_at};
use crate::raw_rows::{Keys, conform, conform_added};

/// The deletes read and written at a time, for a load without a chunk size.
const PAGE: i64 = 10_000;

/// The two raw tables of a load and what it writes to them.
pub(crate) struct Target<'t> {
    /// `__changes` inside the raw catalog.
    pub(crate) changes: &'t str,
    /// The current table inside the raw catalog.
    pub(crate) current: &'t str,
    /// The version of raw that holds every chunk of the load.
    pub(crate) version: Option<VersionRef>,
    /// The schema of the source's rows.
    pub(crate) source: SchemaRef,
    /// The schema of the raw tables.
    pub(crate) schema: SchemaRef,
    /// Whether raw is as the load found it: it holds every column of the load's rows, and no
    /// chunk of the load changed a row.
    pub(crate) unchanged: bool,
}

/// Writes the last commit of the load of `step` and returns its version with the very late
/// rows its `compare`, when `compare` is set, found. A table without `key` is replaced by the
/// load's rows; of a keyed one only the rows of the keys the load touched change
/// (MG-REQ-0460.4), and nothing is written nor committed when there is none
/// (MG-REQ-1355.2).
pub(crate) fn last_commit(
    stores: &mut Stores<'_>,
    reader: &mut IncrementalReader<'_>,
    step: &Step<'_>,
    target: &Target<'_>,
    compare: bool,
) -> Result<(VersionRef, Option<LateRows>), LoadError> {
    let key = &step.load.table.key;
    let mut late = None;
    if key.is_empty() {
        let live = loaded(stores, step, target, None)?;
        let written = stores.raw.write(target.current, WriteMode::Replace, live);
        written.map_err(RawError::Storage)?;
    } else {
        let mut found = match compare {
            true => Some(compared(stores, reader, step, target)?),
            false => None,
        };
        if let Some(found) = &mut found {
            late.clone_from(&found.late);
        }
        let deleted = found.as_ref().map_or(0, |found| found.deleted);
        if let (true, 0, Some(version)) = (target.unchanged, deleted, &target.version) {
            if let Some(found) = found {
                found.close()?;
            }
            return Ok((version.clone(), late));
        }
        if let Some(found) = &mut found {
            append_deletes(stores, step, target, found)?;
            // The deletes are the first rows of a load whose chunks changed none.
            if deleted > 0 && target.version == step.load.raw_version {
                chunk_bound::write(stores.raw, target.version.as_ref(), step)?;
            }
        }
        let again = |found: &mut Option<Found>| found.as_mut().map(Found::again).transpose();
        let replaced = touched(stores, step, target, again(&mut found)?)?;
        let live = loaded(stores, step, target, again(&mut found)?)?;
        let version = target.version.as_ref();
        let written = stores
            .raw
            .write_rows(target.current, version, key, replaced, live);
        written.map_err(RawError::Storage)?;
        if let Some(found) = found {
            found.close()?;
        }
    }
    let version = stores.raw.commit().map_err(RawError::Storage)?;
    Ok((version, late))
}

/// The rows of the load of `step` in `__changes`, as they are read.
pub(crate) fn load_rows(
    stores: &Stores<'_>,
    step: &Step<'_>,
    target: &Target<'_>,
) -> Result<Option<BatchStream>, RawError> {
    rows_at(
        stores.raw,
        target.changes,
        target.version.as_ref(),
        Some(&of_load(&step.load_id)),
    )
}

/// The rows of `rows` that are not deletes.
pub(crate) fn live_rows(rows: &RecordBatch) -> Result<RecordBatch, ArrowError> {
    let mask: BooleanArray = deleted_flags(rows)?
        .iter()
        .map(|deleted| Some(!deleted))
        .collect();
    filter_record_batch(rows, &mask)
}

/// A stream of batches of one schema.
struct Batches<I> {
    schema: SchemaRef,
    batches: I,
}

impl<I: Iterator<Item = Result<RecordBatch, ArrowError>>> Iterator for Batches<I> {
    type Item = I::Item;

    fn next(&mut self) -> Option<I::Item> {
        self.batches.next()
    }
}

impl<I: Iterator<Item = Result<RecordBatch, ArrowError>>> RecordBatchReader for Batches<I> {
    fn schema(&self) -> SchemaRef {
        Arc::clone(&self.schema)
    }
}

/// A failure of the source's connection inside a stream of rows.
fn external(error: mergus_source::ExtractError) -> ArrowError {
    ArrowError::ExternalError(Box::new(error))
}

/// The rows the load of `step` leaves current: those it committed that are not deletes, less
/// those whose key `found` holds as deleted since.
fn loaded(
    stores: &Stores<'_>,
    step: &Step<'_>,
    target: &Target<'_>,
    mut found: Option<Found>,
) -> Result<BatchStream, LoadError> {
    let schema = Arc::clone(&target.schema);
    let rows = load_rows(stores, step, target)?.into_iter().flatten();
    let live = rows.map(move |batch| {
        let batch = conform(&live_rows(&batch?)?, &schema)?;
        match &mut found {
            Some(found) => found.without_deleted(&batch).map_err(external),
            None => Ok(batch),
        }
    });
    Ok(Box::new(Batches {
        schema: Arc::clone(&target.schema),
        batches: live,
    }))
}

/// The keys whose current rows the load of `step` replaces: those of its rows, then those
/// `found` holds as deleted.
fn touched(
    stores: &Stores<'_>,
    step: &Step<'_>,
    target: &Target<'_>,
    found: Option<Found>,
) -> Result<BatchStream, LoadError> {
    let load = step.load;
    let keys = Keys::new(&target.schema, &load.table.key);
    let keys = keys.map_err(|error| rows_error(load, error))?;
    let schema = keys.schema();
    let of_schema = Arc::clone(&schema);
    let rows = load_rows(stores, step, target)?.into_iter().flatten();
    let rows = rows.map(move |batch| keys.batch([&batch?]));
    let deleted = found.into_iter().flat_map(move |mut found| {
        let schema = Arc::clone(&of_schema);
        pages(found.deleted, PAGE).map(move |first| {
            let page = found.page(first, PAGE, None).map_err(external)?;
            joined(&page, &schema)
        })
    });
    Ok(Box::new(Batches {
        schema,
        batches: rows.chain(deleted),
    }))
}

/// `batches` as one batch of `schema`.
fn joined(batches: &[RecordBatch], schema: &SchemaRef) -> Result<RecordBatch, ArrowError> {
    let batches = batches
        .iter()
        .map(|batch| conform(batch, schema))
        .collect::<Result<Vec<_>, _>>()?;
    concat_batches(schema, &batches)
}

/// The first position of each page of `rows` of `count` rows.
fn pages(count: i64, rows: i64) -> impl Iterator<Item = i64> + Send {
    std::iter::successors(Some(0_i64), move |first| first.checked_add(rows))
        .take_while(move |first| *first < count)
}

/// Compares the source with the current rows of the table once the load of `step` is
/// applied (MG-REQ-0415.3): DuckDB finds the keys in the tables both sides are written to
/// (MG-REQ-0460.3).
fn compared(
    stores: &Stores<'_>,
    reader: &mut IncrementalReader<'_>,
    step: &Step<'_>,
    target: &Target<'_>,
) -> Result<Found, LoadError> {
    let load = step.load;
    let arrow = |error| LoadError::Raw(rows_error(load, error));
    let fields: Vec<Field> = target
        .schema
        .fields()
        .iter()
        .map(|field| field.as_ref())
        .filter(|field| {
            load.table.key.contains(field.name())
                || load.table.incremental.as_ref() == Some(field.name())
        })
        .cloned()
        .collect();
    let columns: Vec<ResultColumn> = fields
        .iter()
        .filter_map(|field| {
            Some(ResultColumn {
                name: field.name().clone(),
                data_type: duckdb_type(field.data_type())?.into(),
            })
        })
        .collect();
    let narrow: SchemaRef = Arc::new(Schema::new(fields));
    let mut comparison: Comparison = reader.comparison(&columns, step.extracted_at)?;
    let current = rows_at(stores.raw, target.current, target.version.as_ref(), None)?;
    for batch in current.into_iter().flatten() {
        let batch = conform_added(&read(batch)?, &narrow).map_err(arrow)?;
        comparison.current(&batch)?;
    }
    for batch in load_rows(stores, step, target)?.into_iter().flatten() {
        let batch = read(batch)?;
        let deleted = BooleanArray::from(deleted_flags(&batch).map_err(arrow)?);
        let batch = conform_added(&batch, &narrow).map_err(arrow)?;
        comparison.loaded(&batch, deleted)?;
    }
    Ok(comparison.find()?)
}

/// Appends to `__changes` the deletes `found` holds, a page at a time, with the last known
/// values of their rows: those of the current table, or of the load itself for a row it read
/// that the source deleted since (MG-REQ-0415.3, MG-REQ-0518.2).
fn append_deletes(
    stores: &mut Stores<'_>,
    step: &Step<'_>,
    target: &Target<'_>,
    found: &mut Found,
) -> Result<(), LoadError> {
    let load = step.load;
    let arrow = |error| LoadError::Raw(rows_error(load, error));
    let keys = Keys::new(&target.schema, &load.table.key).map_err(arrow)?;
    let rows = load.chunk_rows.map_or(PAGE, |rows| i64::from(rows.get()));
    let version = target.version.as_ref();
    for first in pages(found.deleted, rows) {
        for (table, of_load) in [(target.current, false), (target.changes, true)] {
            let page = found.page(first, rows, Some(of_load))?;
            let page = joined(&page, &keys.schema()).map_err(arrow)?;
            if page.num_rows() == 0 {
                continue;
            }
            let mut last_known = Vec::new();
            let selected = RowFilter::Keys(page);
            let read_back = rows_at(stores.raw, table, version, Some(&selected))?;
            for batch in read_back.into_iter().flatten() {
                let batch = read(batch)?;
                let batch = match of_load {
                    true => own_live(&batch, &step.load_id).map_err(arrow)?,
                    false => batch,
                };
                last_known.push(conform_added(&batch, &target.schema).map_err(arrow)?);
            }
            let metadata = step.metadata();
            let deletes = stamped(&last_known, &target.source, &target.schema, &metadata, true);
            let deletes = deletes.map_err(arrow)?;
            let stream = Batches {
                schema: deletes.schema(),
                batches: std::iter::once(Ok(deletes)),
            };
            let appended = stores
                .raw
                .write(target.changes, WriteMode::Append, Box::new(stream));
            appended.map_err(RawError::Storage)?;
        }
    }
    Ok(())
}

/// The rows of `rows` of the load `load_id` that are not deletes.
fn own_live(rows: &RecordBatch, load_id: &str) -> Result<RecordBatch, ArrowError> {
    let mask: BooleanArray = load_ids(rows)?
        .iter()
        .map(|id| Some(id == load_id))
        .collect();
    live_rows(&filter_record_batch(rows, &mask)?)
}

#[cfg(test)]
mod tests {
    use super::pages;

    #[test]
    fn mg_req_0460_the_pages_cover_every_row_and_no_more() {
        let of = |count, rows| pages(count, rows).collect::<Vec<_>>();
        assert_eq!(of(5, 2), [0, 2, 4]);
        assert_eq!(of(4, 2), [0, 2]);
        assert!(of(0, 2).is_empty());
        // The last page of a table as long as one can be ends the pages.
        assert_eq!(of(i64::MAX, i64::MAX - 1), [0, i64::MAX - 1]);
    }
}
