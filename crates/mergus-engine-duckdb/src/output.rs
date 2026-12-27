//! The output of a segment: the step's rows streamed from DuckDB one batch at a time,
//! conformed to the declared schema, and left at the output boundary (MG-REQ-0633).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use arrow::datatypes::Schema;
use arrow::record_batch::RecordBatch;
use mergus_ports::{
    CancelToken, Database, DatabaseConnection, DatabaseLocation, FileSystem, PortError, SqlText,
    message, quote_identifier, sql,
};

use crate::error::rejected;
use crate::exact::{conform, duckdb_type, held, nullable, unrepresentable};
use crate::segment::{path_value, unless_cancelled};
use crate::stored::stored_batch;
use crate::transport::ArrowSink;
use crate::{EngineError, Segment};

/// The table of the output session a Parquet output is gathered in before it is written.
const OUTPUT_TABLE: &str = "mergus_output";

/// The result of a segment: what computes it, the DuckDB type of each of its columns, by its
/// declared name, and what stops it.
pub(crate) struct StepResult<'s> {
    pub(crate) segment: &'s Segment,
    pub(crate) types: BTreeMap<String, String>,
    pub(crate) cancel: &'s CancelToken,
}

/// Streams the rows of the step's SQL out of `session`, names its columns as the declared
/// output schema does when DuckDB cannot tell two of them apart (MG-REQ-0639), conforms each
/// batch to that schema and gives it to `sink`, so that Rust never holds more than one batch. It
/// stops at the first batch that comes once `cancel` is set (MG-REQ-0708.1). DuckDB failing
/// while it computes the rows, for example on a value it cannot convert, is a failure of the
/// step's SQL (MG-REQ-0134.1); a failure of `sink` keeps its kind.
pub(crate) fn stream(
    session: &mut dyn DatabaseConnection,
    result: &StepResult<'_>,
    sink: &mut dyn FnMut(&RecordBatch) -> Result<(), EngineError>,
) -> Result<(), EngineError> {
    let (segment, cancel) = (result.segment, result.cancel);
    let output = &segment.output;
    let mut failure = None;
    let streamed = session.query_arrow_each(&segment.sql, &segment.params, &mut |batch| {
        let handled = unless_cancelled(cancel)
            .and_then(|()| stored_batch(&output.name, batch, &output.schema))
            .and_then(|batch| held(&output.name, &batch, &result.types))
            .and_then(|batch| conform(&output.name, &batch, &output.schema))
            .and_then(|batch| sink(&batch));
        handled.map_err(|error| {
            failure = Some(error);
            PortError::Failed(message!("engine-duckdb-segment-stopped"))
        })
    });
    match (streamed, failure) {
        (_, Some(error)) => Err(error),
        (Err(error), None) => Err(rejected(&output.name, error.into())),
        (Ok(()), None) => Ok(()),
    }
}

/// Writes the rows of `segment` as its Arrow IPC file, one batch at a time. A file whose write
/// failed is removed, so that no reader finds it truncated.
pub(crate) fn write_shared(
    session: &mut dyn DatabaseConnection,
    files: &dyn FileSystem,
    result: &StepResult<'_>,
) -> Result<(), EngineError> {
    let segment = result.segment;
    let path = &segment.output.boundary.path;
    let mut sink = match ArrowSink::create(files, path, &nullable(&segment.output.schema)) {
        Ok(sink) => sink,
        Err(error) => {
            files.remove_file(path).ok();
            return Err(error);
        }
    };
    let streamed = stream(session, result, &mut |batch| sink.write(batch));
    let written = match streamed {
        Ok(()) => sink.finish(),
        Err(error) => {
            // The stream is closed before the file is removed, so no buffer writes it again.
            drop(sink);
            Err(error)
        }
    };
    if written.is_err() {
        // The write error is the one reported; the partial file is removed on a best effort.
        files.remove_file(path).ok();
    }
    written
}

/// Returns the DuckDB file that holds a Parquet output before it is written: next to the
/// output file, in the run's work directory, named after it.
pub(crate) fn scratch(segment: &Segment) -> PathBuf {
    let path = &segment.output.boundary.path;
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".duckdb");
    path.with_file_name(name)
}

/// Writes the rows of `segment` as its Parquet file without holding them in memory: each
/// batch is appended to a table of a second DuckDB session backed by [`scratch`], which
/// DuckDB's `COPY` then writes. The scratch file, its write-ahead log and its spill directory
/// are removed before, and after whether the write succeeds or fails.
pub(crate) fn write_parquet(
    session: &mut dyn DatabaseConnection,
    database: &dyn Database,
    files: &dyn FileSystem,
    result: &StepResult<'_>,
) -> Result<(), EngineError> {
    let scratch = scratch(result.segment);
    remove(files, &scratch)?;
    let written = gather_and_copy(session, database, &scratch, result);
    let removed = remove(files, &scratch);
    // A failure of the segment is the one reported; a failed removal after it is reported
    // only when the segment succeeded.
    written.and(removed)
}

/// Gathers the rows of `segment` in the DuckDB file `scratch` and copies them to the Parquet
/// file of its output. The second session is closed when this returns. Once `cancel` is set,
/// nothing more is gathered, and the copy is not started or is interrupted.
fn gather_and_copy(
    session: &mut dyn DatabaseConnection,
    database: &dyn Database,
    scratch: &Path,
    result: &StepResult<'_>,
) -> Result<(), EngineError> {
    let (output, cancel) = (&result.segment.output, result.cancel);
    // This session runs no step SQL, only the statements below, so it needs no macros.
    let mut gathered = database.connect(&DatabaseLocation::File(scratch.to_path_buf()))?;
    gathered.interrupt_on(cancel);
    create_table(
        gathered.as_mut(),
        &output.name,
        OUTPUT_TABLE,
        &output.schema,
    )?;
    let table = OUTPUT_TABLE;
    stream(session, result, &mut |batch| {
        gathered
            .append_arrow(table, batch)
            .map_err(EngineError::from)
    })?;
    unless_cancelled(cancel)?;
    let path = path_value(&output.boundary)?;
    let quoted = quote_identifier(OUTPUT_TABLE);
    let copy = sql!("COPY {quoted} TO ? (FORMAT parquet)", quoted);
    gathered.execute(&copy, &[path])?;
    Ok(())
}

/// Removes the DuckDB file `path`, its write-ahead log `<path>.wal` and its spill directory
/// `<path>.tmp`, those that exist.
///
/// Fails with [`EngineError::Scratch`] when one exists and cannot be removed, so that a stale
/// or locked scratch file is reported as itself.
pub(crate) fn remove(files: &dyn FileSystem, path: &Path) -> Result<(), EngineError> {
    let with = |suffix: &str| {
        let mut name = path.as_os_str().to_os_string();
        name.push(suffix);
        PathBuf::from(name)
    };
    let fail = |file: &Path, source: PortError| EngineError::Scratch {
        path: file.display().to_string(),
        source,
    };
    for file in [path.to_path_buf(), with(".wal")] {
        if files.exists(&file).map_err(|error| fail(&file, error))? {
            files
                .remove_file(&file)
                .map_err(|error| fail(&file, error))?;
        }
    }
    let spill = with(".tmp");
    if files.exists(&spill).map_err(|error| fail(&spill, error))? {
        files
            .remove_dir_all(&spill)
            .map_err(|error| fail(&spill, error))?;
    }
    Ok(())
}

/// Creates the table `table` with the columns of `schema`, each in the DuckDB type that holds
/// it exactly. `label` names the input or output in errors.
pub(crate) fn create_table(
    session: &mut dyn DatabaseConnection,
    label: &str,
    table: &str,
    schema: &Schema,
) -> Result<(), EngineError> {
    let mut columns = Vec::with_capacity(schema.fields().len());
    for field in schema.fields() {
        let data_type = duckdb_type(field.data_type())
            .map_err(|reason| unrepresentable(label, field.name(), reason))?;
        let name = quote_identifier(field.name());
        columns.push(sql!("{name} {data_type}", name, data_type));
    }
    let table = quote_identifier(table);
    let columns = SqlText::join(columns, &sql!(", "));
    let create = sql!("CREATE TABLE {table} ({columns})", table, columns);
    session.execute(&create, &[])?;
    Ok(())
}
