//! The PII detector on the files of a load (MG-REQ-0406, MG-REQ-0406.5): the columns raw does
//! not have are checked by name while the files are prepared, then by a sample of their first
//! values, read ahead before any file is committed.

use std::collections::BTreeMap;

use arrow::array::RecordBatch;
use arrow::datatypes::SchemaRef;
use mergus_ports::{DatabaseConnection, FileSystem};

use mergus_source::{DeletePolicy, FileFormat, SOURCE_SHEET};

use crate::Stores;
use crate::file_error::FileLoadError;
use crate::file_load::rows_error;
use crate::file_prepare::Prepared;
use crate::file_read::{Ctx, read_one};
use crate::file_rows::{RawTypes, source_schema};
use crate::held::{Detected, Detector, required};

/// The detector of the load of `ctx`, over the columns flagged by their name while its
/// files were prepared, then the raw columns of `types`.
fn detector(ctx: &Ctx<'_>, types: &RawTypes) -> Detector {
    let columns = ctx
        .pii
        .named()
        .into_iter()
        .chain(types.iter().map(|(raw, _)| raw.clone()))
        // The name of a sheet is not a value of the source.
        .filter(|raw| ctx.options.format != FileFormat::Excel || raw != SOURCE_SHEET);
    Detector::new(
        (&ctx.load.source.name, &ctx.load.table.name),
        columns,
        ctx.pii.existing(),
        ctx.pii.decisions(),
    )
    .requiring(required(ctx.load.table, &DeletePolicy::None))
}

/// The raw types and source schema of a load once the PII detector decided, with the rows
/// read ahead and what the detector reports.
pub(crate) struct Sampled {
    /// The raw types, without the columns the detector flagged by their sample.
    pub(crate) types: RawTypes,
    /// The source schema of `types`.
    pub(crate) source: SchemaRef,
    /// The rows of each file read ahead, by the index of the file.
    pub(crate) ahead: BTreeMap<usize, RecordBatch>,
    /// What the detector reports.
    pub(crate) detected: Detected,
}

/// The load of `ctx` once the PII detector decided on the columns of `files`, whose raw
/// types are `types`: while it waits for its sample, the files are read in order, with every
/// column, until the sample is complete or the files end; the columns it flags are then left
/// out of the types, and of the rows read ahead (MG-REQ-0406.1). Nothing is committed.
pub(crate) fn sampled(
    stores: &Stores<'_>,
    (connection, fs): (&mut dyn DatabaseConnection, &dyn FileSystem),
    ctx: &Ctx<'_>,
    files: &[Prepared],
    types: RawTypes,
) -> Result<Sampled, FileLoadError> {
    let source = source_schema(connection, &types)?;
    let mut detector = detector(ctx, &types);
    let mut ahead = BTreeMap::new();
    for (index, file) in files.iter().enumerate() {
        if !detector.waiting() || detector.complete() {
            break;
        }
        if stores
            .cancel
            .is_some_and(mergus_ports::CancelToken::is_cancelled)
        {
            return Err(FileLoadError::Cancelled);
        }
        let rows = read_one(connection, fs, ctx, file, (&types, &source))?;
        detector
            .observe([&rows])
            .map_err(|error| rows_error(ctx.load, error))?;
        ahead.insert(index, rows);
    }
    detector.decide();
    // MG-REQ-0406.6: before anything of the table is written.
    if let Some(error) = detector.required_flagged() {
        return Err(error.into());
    }
    let (types, source) = without(connection, (types, source), &detector.sampled())?;
    for rows in ahead.values_mut() {
        *rows = detector
            .strip(rows)
            .map_err(|error| rows_error(ctx.load, error))?;
    }
    let detected = detector.report();
    Ok(Sampled {
        types,
        source,
        ahead,
        detected,
    })
}

/// `types` and their `source` schema without the columns `flagged`.
fn without(
    connection: &mut dyn DatabaseConnection,
    (types, source): (RawTypes, SchemaRef),
    flagged: &[String],
) -> Result<(RawTypes, SchemaRef), FileLoadError> {
    if flagged.is_empty() {
        return Ok((types, source));
    }
    let types: RawTypes = types
        .into_iter()
        .filter(|(raw, _)| !flagged.contains(raw))
        .collect();
    let source = source_schema(connection, &types)?;
    Ok((types, source))
}
