//! What a file load reads when it starts or resumes: the files to prepare, the files an
//! unfinished load committed that stay as they are, and the rows of `__changes` to rewrite
//! (MG-REQ-0453.4, MG-REQ-0456.4).

use std::collections::BTreeSet;

use arrow::array::{BooleanArray, RecordBatch};
use arrow::compute::filter_record_batch;
use arrow::datatypes::SchemaRef;
use mergus_ports::{DatabaseConnection, FileSystem};
use mergus_source::{FileFormat, FileScan, sniff_dialect};

use crate::file_current::texts;
use crate::file_error::FileLoadError;
use crate::file_load::rows_error;
use crate::file_plan::{Action, Plan, Planned};
use crate::file_prepare::{Prepared, prepare};
use crate::file_read::{Ctx, Read};
use crate::file_rows::{FILE_COLUMNS, RawTypes};
use crate::raw_rows::{METADATA, raw_schema};
use crate::registry::micros;

/// The state of a load before its first file: the schema of raw, and the rows of `__changes`
/// to rewrite with the raw columns the load adds, less the rows of the files it reads again.
pub(crate) fn begin(
    ctx: &Ctx<'_>,
    files: &[Prepared],
    history: Option<&RecordBatch>,
    held: Option<&RawTypes>,
    (types, source): (&RawTypes, &SchemaRef),
) -> Result<Read, FileLoadError> {
    let again: BTreeSet<&str> = files
        .iter()
        .map(|file| file.planned.file.path.as_str())
        .filter(|path| {
            ctx.step
                .resumed
                .as_ref()
                .is_some_and(|done| done.contains(*path))
        })
        .collect();
    let widened = held.is_some_and(|held| held.len() < types.len());
    let rewrite = match history.filter(|_| widened || !again.is_empty()) {
        Some(history) => {
            let mine = texts(history, METADATA[0]).map_err(|error| rows_error(ctx.load, error))?;
            let file =
                texts(history, FILE_COLUMNS[0]).map_err(|error| rows_error(ctx.load, error))?;
            let keep: BooleanArray = mine
                .iter()
                .zip(&file)
                .map(|(id, file)| {
                    let stale = id.as_deref() == Some(ctx.step.load_id.as_str())
                        && file.as_deref().is_some_and(|file| again.contains(file));
                    Some(!stale)
                })
                .collect();
            let rows =
                filter_record_batch(history, &keep).map_err(|error| rows_error(ctx.load, error))?;
            Some(rows)
        }
        None => None,
    };
    Ok(Read {
        schema: Some(raw_schema(source)),
        widen: rewrite,
        ..Read::default()
    })
}

/// The files of `plan` to read, prepared, and the files an unfinished load committed and
/// that were not modified since it started, kept as they are (MG-REQ-0453.4). A Parquet file
/// keeps the columns of the projection and the key (MG-REQ-0454.3).
pub(crate) fn prepare_all(
    ports: (&mut dyn DatabaseConnection, &dyn FileSystem),
    ctx: &mut Ctx<'_>,
    plan: &Plan,
) -> Result<(Vec<Prepared>, Vec<Planned>), FileLoadError> {
    let (connection, fs) = ports;
    let wanted: Option<BTreeSet<String>> = ctx
        .load
        .projection
        .map(|columns| columns.iter().chain(&ctx.load.table.key).cloned().collect());
    let started = micros(ctx.step.extracted_at).div_euclid(1_000_000);
    let (mut files, mut kept) = (Vec::new(), Vec::new());
    for planned in plan
        .files
        .iter()
        .filter(|planned| planned.action == Action::Read)
    {
        let committed = ctx
            .step
            .resumed
            .as_ref()
            .is_some_and(|done| done.contains(&planned.file.path));
        if committed && planned.file.modified < started {
            kept.push(planned.clone());
            continue;
        }
        let directory = ctx.load.directory;
        let prepared = prepare(
            (&mut *connection, fs),
            (directory, ctx.options, ctx.pii),
            planned.clone(),
            wanted.as_ref(),
            &mut ctx.names,
        )?;
        files.push(prepared);
    }
    Ok((files, kept))
}

/// The dialect a CSV file an unfinished load committed was read with: sniffed again, as it
/// depends only on the file's bytes (MG-REQ-0454.1).
pub(crate) fn kept_dialect(
    connection: &mut dyn DatabaseConnection,
    ctx: &Ctx<'_>,
    planned: &Planned,
) -> Result<Option<String>, FileLoadError> {
    if ctx.options.format != FileFormat::Csv || planned.file.size == 0 {
        return Ok(None);
    }
    let path = ctx.load.directory.join(&planned.file.path);
    let scan = FileScan {
        path: &path,
        relative: &planned.file.path,
        format: ctx.options.format,
        csv: &ctx.options.csv,
        json_array: false,
    };
    Ok(Some(sniff_dialect(connection, scan)?.to_json()))
}
