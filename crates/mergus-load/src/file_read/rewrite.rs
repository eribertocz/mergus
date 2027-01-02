//! The commit of a load of files, with its registry rows (MG-REQ-0457, MG-REQ-0458, MG-REQ-0469).

use arrow::array::{RecordBatch, RecordBatchIterator};
use arrow::compute::concat_batches;
use arrow::datatypes::SchemaRef;
use mergus_adapter::{BatchStream, RowFilter, WriteMode};
use mergus_source::Vanished;

use super::{Ctx, Read};
use crate::file_current::{Leaving, final_rows};
use crate::file_error::FileLoadError;
use crate::file_load::{FileOutcome, rows_error};
use crate::file_plan::{Action, Plan};
use crate::file_registry::{FileRecord, FileStatus};
use crate::file_rows::widened;
use crate::raw_reads::{columns_at, read as read_back, rows_at};
use crate::raw_rows::holds;
use crate::{RawError, Stores};

/// The commit of the load, which adds its rows, changes the current table by file and holds its
/// marks (MG-REQ-0469, MG-REQ-0457, MG-REQ-0458, MG-REQ-0542.1).
pub(crate) fn finish(
    stores: &mut Stores<'_>,
    ctx: &mut Ctx<'_>,
    plan: &Plan,
    mut read: Read,
) -> Result<FileOutcome, FileLoadError> {
    if let Some(schema) = read.schema.clone() {
        rewrite(stores, ctx, plan, &read, &schema)?;
    }
    let mut records: Vec<FileRecord> = plan
        .files
        .iter()
        .filter_map(|planned| match planned.action {
            Action::Read => read.records.remove(&planned.file.path),
            Action::Touched | Action::Duplicate(_) => Some(planned.record(0, None)),
        })
        .collect();
    records.extend(plan.vanished.iter().cloned());
    records.sort_by(|left, right| left.path.cmp(&right.path));
    let version = ctx
        .step
        .register(stores, read.rows, &records, ctx.names.given())?;
    Ok(FileOutcome {
        load_id: ctx.step.load_id.clone(),
        resumed: ctx.step.resumed,
        mode: ctx.step.mode,
        version,
        rows: read.rows,
        files: records,
        duplicates: Vec::new(),
        missing_columns: read.missing,
        no_match: None,
        renumbered: ctx.names.renumbered().to_vec(),
        held: Vec::new(),
        passed: Vec::new(),
        notices: read.notices,
        unread_sheets: read.unread,
    })
}

/// Appends the rows of the load to `__changes`, with its deletes, and changes the rows of the
/// current table of the files, or of the keys, the load touched (MG-REQ-0457, MG-REQ-0518.1,
/// MG-REQ-0460.4).
fn rewrite(
    stores: &mut Stores<'_>,
    ctx: &Ctx<'_>,
    plan: &Plan,
    read: &Read,
    schema: &SchemaRef,
) -> Result<(), FileLoadError> {
    let load = ctx.load;
    let error = |error| rows_error(load, error);
    let step = ctx.step;
    let leaving = leaving(plan, ctx.options.vanished);
    if leaving.is_empty() && is_unchanged(stores, ctx, read, schema)? {
        return Ok(());
    }
    let loaded = loaded(ctx, read, schema)?;
    let gone = gone(stores, ctx, &leaving, schema)?;
    let key = &load.table.key;
    let rows = final_rows(&gone, &loaded, &leaving, key, &step.metadata())
        .map_err(error)?
        .map_err(|repeated| RawError::RepeatedKey {
            source_name: load.source.name.clone(),
            table: load.table.name.clone(),
            key: repeated.key,
        })?;
    let added = concat_batches(schema, [&loaded, &rows.deletes]).map_err(error)?;
    if added.num_rows() != 0 || read.widens {
        let written = stores
            .store
            .write(&ctx.changes, WriteMode::Append, stream(added));
        written.map_err(RawError::Storage)?;
    }
    let (replaced, current) = (stream(rows.replaced), stream(rows.current));
    let version = load.version.as_ref();
    let written = stores
        .store
        .write_rows(&ctx.current, version, &rows.key, replaced, current);
    Ok(written.map_err(RawError::Storage)?)
}

/// Whether the load changes nothing in raw: no file gave a row, and the current table already
/// holds each column of `schema`. It then writes nothing of raw (MG-REQ-1355.2).
fn is_unchanged(
    stores: &Stores<'_>,
    ctx: &Ctx<'_>,
    read: &Read,
    schema: &SchemaRef,
) -> Result<bool, FileLoadError> {
    if !read.kept.is_empty() || read.widens {
        return Ok(false);
    }
    let version = ctx.load.version.as_ref();
    let current = columns_at(stores.store, &ctx.current, version)?;
    Ok(current.is_some_and(|current| holds(&current.schema(), schema)))
}

/// The rows of the files the load read, in the order of their paths, with the columns of
/// `schema`.
fn loaded(ctx: &Ctx<'_>, read: &Read, schema: &SchemaRef) -> Result<RecordBatch, FileLoadError> {
    let parts = ctx.step.parts.borrow();
    let mut loaded = Vec::new();
    for path in &read.kept {
        loaded.extend(parts.rows_of(path).map_err(FileLoadError::Parts)?);
    }
    Ok(widened(&loaded, schema).map_err(|error| rows_error(ctx.load, error))?)
}

/// `rows` as a stream.
fn stream(rows: RecordBatch) -> BatchStream {
    let schema = rows.schema();
    Box::new(RecordBatchIterator::new([Ok(rows)], schema))
}

/// The rows of the current table of the files `leaving`, with the columns of `schema`.
fn gone(
    stores: &Stores<'_>,
    ctx: &Ctx<'_>,
    leaving: &Leaving,
    schema: &SchemaRef,
) -> Result<RecordBatch, FileLoadError> {
    let error = |error| rows_error(ctx.load, error);
    let mut gone = Vec::new();
    if let Some(files) = leaving.files().map_err(error)? {
        let version = ctx.load.version.as_ref();
        let files = RowFilter::Keys(files);
        let rows = rows_at(stores.store, &ctx.current, version, Some(&files))?;
        for batch in rows.into_iter().flatten() {
            gone.push(read_back(batch)?);
        }
    }
    Ok(widened(&gone, schema).map_err(error)?)
}

/// The files of `plan` whose earlier rows leave the current table.
fn leaving(plan: &Plan, vanished: Vanished) -> Leaving {
    let gone: Vec<&str> = plan
        .vanished
        .iter()
        .filter(|record| record.status == FileStatus::Vanished)
        .map(|record| record.path.as_str())
        .collect();
    let mut leaving = Leaving::default();
    for path in &plan.leaving {
        if vanished == Vanished::Delete && gone.contains(&path.as_str()) {
            leaving.vanished.insert(path.clone());
        } else {
            leaving.changed.insert(path.clone());
        }
    }
    leaving
}
