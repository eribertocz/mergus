//! Writing the rows of a file load to raw (MG-REQ-0453.4, MG-REQ-0457).

use std::sync::Arc;

use arrow::array::{ArrayRef, RecordBatch, RecordBatchIterator, StringArray};
use mergus_adapter::{BatchStream, StorageAdapter, WriteMode};

use crate::file_error::FileLoadError;
use crate::file_load::rows_error;
use crate::file_read::{Ctx, Read};
use crate::file_rows::FILE_COLUMNS;
use crate::raw_rows::METADATA;
use crate::unclassified::check_classified;
use crate::{RawError, Stores};

/// Appends `rows` to `__changes` in a commit of their own; returns the number of rows.
pub(crate) fn commit_file(
    stores: &mut Stores<'_>,
    ctx: &mut Ctx<'_>,
    read: &mut Read,
    rows: RecordBatch,
) -> Result<i64, FileLoadError> {
    let count = i64::try_from(rows.num_rows()).unwrap_or(i64::MAX);
    if count == 0 {
        return Ok(0);
    }
    // INV-07 asserted before anything of the file is written (MG-REQ-0146).
    let held: Vec<String> = read
        .detected
        .held
        .iter()
        .map(|held| held.column.clone())
        .collect();
    let table = (ctx.load.source.name.as_str(), ctx.load.table.name.as_str());
    check_classified(table, &held, &rows.schema())?;
    stage_changes(stores.raw, ctx, read, rows)?;
    ctx.raw_version = Some(stores.raw.commit().map_err(RawError::Storage)?);
    ctx.committed = true;
    Ok(count)
}

/// Stages `rows` to append to `__changes`, which gains the columns they add. The rows this
/// load committed for the files it read again leave with them.
pub(crate) fn stage_changes(
    raw: &mut dyn StorageAdapter,
    ctx: &Ctx<'_>,
    read: &mut Read,
    rows: RecordBatch,
) -> Result<(), FileLoadError> {
    read.widens = false;
    let again = std::mem::take(&mut read.again);
    if again.is_empty() {
        return stage(raw, &ctx.changes, WriteMode::Append, rows);
    }
    let ids: StringArray = again.iter().map(|_| Some(&ctx.step.load_id)).collect();
    let files: StringArray = again.iter().map(Some).collect();
    let key = [METADATA[0], FILE_COLUMNS[0]];
    let stale = [Arc::new(ids) as ArrayRef, Arc::new(files)];
    let stale = RecordBatch::try_from_iter(key.into_iter().zip(stale))
        .map_err(|error| rows_error(ctx.load, error))?;
    replace(
        raw,
        (&ctx.changes, ctx),
        &key.map(str::to_owned),
        stale,
        rows,
    )
}

/// Stages `rows` for `table` in place of its rows whose key, the columns `key`, is one of
/// `replaced` (MG-REQ-0285.2).
pub(crate) fn replace(
    raw: &mut dyn StorageAdapter,
    (table, ctx): (&str, &Ctx<'_>),
    key: &[String],
    replaced: RecordBatch,
    rows: RecordBatch,
) -> Result<(), FileLoadError> {
    let version = ctx.raw_version.as_ref();
    raw.write_rows(table, version, key, stream(replaced), stream(rows))
        .map_err(RawError::Storage)?;
    Ok(())
}

/// `rows` as a stream.
pub(crate) fn stream(rows: RecordBatch) -> BatchStream {
    let schema = rows.schema();
    Box::new(RecordBatchIterator::new([Ok(rows)], schema))
}

/// Stages `rows` for `table` through `raw`.
pub(crate) fn stage(
    raw: &mut dyn StorageAdapter,
    table: &str,
    mode: WriteMode,
    rows: RecordBatch,
) -> Result<(), FileLoadError> {
    raw.write(table, mode, stream(rows))
        .map_err(RawError::Storage)?;
    Ok(())
}
