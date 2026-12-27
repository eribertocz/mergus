//! Copies a step's rows into its candidate one batch at a time, checking the cancel token
//! (MG-REQ-0708.1), the wall time and the rows written (MG-REQ-0718.2) and the wall time of
//! the model's step (MG-REQ-0739.2) before each batch.

use std::io::{Seek, SeekFrom};
use std::path::Path;

use arrow::ipc::reader::FileReader;
use arrow::ipc::writer::FileWriter;
use mergus_ports::{CancelToken, FileSystem, PortError, message};

use super::RunError;
use super::checksum::Checksummed;
use super::limits::{Meter, StepWatch};

/// What [`copy_result`] wrote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Copied {
    /// The rows.
    pub(crate) rows: u64,
    /// The size of the file written.
    pub(crate) bytes: u64,
    /// The checksum of the bytes written (MG-REQ-0707.1).
    pub(crate) checksum: String,
}

/// Copies the Arrow IPC file `from` to `to`, batch by batch, and returns its rows, the
/// size of `to` and the checksum of its bytes; `None`
/// when `cancel` was set between two batches, leaving `to` incomplete. A limit stops it
/// before the batch that would exceed it, and so does the model's `wall_time` measured by
/// `watch`, also leaving `to` incomplete; `failed` turns a
/// port error into the run's. The written file is flushed explicitly, so that an error of a
/// buffered write, such as a full disk, fails the copy instead of being lost when the
/// writer is dropped.
pub(crate) fn copy_result(
    files: &dyn FileSystem,
    from: &Path,
    to: &Path,
    cancel: &CancelToken,
    (meter, watch): (&Meter<'_>, &StepWatch<'_>),
    failed: impl Fn(PortError) -> RunError,
) -> Result<Option<Copied>, RunError> {
    let arrow = |error: arrow::error::ArrowError| {
        failed(PortError::Failed(message!(
            "cycle-of",
            name = from.display().to_string(),
            error
        )))
    };
    let reader = FileReader::try_new(files.open(from).map_err(&failed)?, None).map_err(arrow)?;
    let target = files.create(to).map_err(&failed)?;
    let mut writer =
        FileWriter::try_new(Checksummed::new(target), &reader.schema()).map_err(arrow)?;
    let mut rows: u64 = 0;
    for batch in reader {
        if cancel.is_cancelled() {
            return Ok(None);
        }
        meter.check_time().map_err(RunError::Limit)?;
        watch.check().map_err(RunError::ModelTime)?;
        let batch = batch.map_err(arrow)?;
        let batch_rows = u64::try_from(batch.num_rows()).unwrap_or(u64::MAX);
        meter.write_rows(batch_rows).map_err(RunError::Limit)?;
        writer.write(&batch).map_err(arrow)?;
        rows = rows.saturating_add(batch_rows);
    }
    let written = writer.into_inner().map_err(arrow)?;
    let checksum = written.finish().map_err(|error| {
        failed(PortError::Failed(message!(
            "cycle-of",
            name = to.display().to_string(),
            error
        )))
    })?;
    let size = files
        .open(to)
        .and_then(|mut file| {
            file.seek(SeekFrom::End(0)).map_err(|error| {
                PortError::Failed(message!("cycle-of", name = to.display().to_string(), error))
            })
        })
        .map_err(&failed)?;
    Ok(Some(Copied {
        rows,
        bytes: size,
        checksum,
    }))
}
