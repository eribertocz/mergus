//! The load id, start and mode of a file load, the unfinished load it resumes
//! (MG-REQ-0453.4), and its failure (MG-REQ-0514.1).

use std::collections::BTreeSet;

use arrow::array::{Array, AsArray, RecordBatch};
use arrow::compute::cast;
use arrow::datatypes::{DataType, TimeUnit, TimestampMicrosecondType};
use mergus_adapter::VersionRef;
use mergus_ports::Timestamp;
use mergus_source::RawColumn;

use crate::file_current::texts;
use crate::file_error::FileLoadError;
use crate::file_load::FileLoad;
use crate::file_names::stage_names;
use crate::file_registry::{FileRecord, stage_files};
use crate::file_rows::FILE_COLUMNS;
use crate::raw_rows::{METADATA, Metadata};
use crate::registry::checked_record_load;
use crate::registry::micros;
use crate::{LoadMode, LoadRecord, LoadResult, RawError, Stores};

/// A load of `__changes` with no row in `ops.loads`, and the files it committed.
#[derive(Clone, Debug)]
pub(crate) struct Resume {
    /// Its load id.
    pub(crate) load_id: String,
    /// Its `_extracted_at`.
    pub(crate) extracted_at: Timestamp,
    /// The files whose rows it committed.
    pub(crate) files: BTreeSet<String>,
}

/// The identity of one file load.
#[derive(Clone, Debug)]
pub(crate) struct FileStep {
    /// The source.
    pub(crate) source: String,
    /// The declared table.
    pub(crate) table: String,
    /// The load id.
    pub(crate) load_id: String,
    /// Its `_extracted_at`.
    pub(crate) extracted_at: Timestamp,
    /// Its mode (MG-REQ-0453.6).
    pub(crate) mode: LoadMode,
    /// The files an unfinished load it resumes committed; `None` for a new load.
    pub(crate) resumed: Option<BTreeSet<String>>,
}

impl FileStep {
    /// The step of `load`: the unfinished load `resume` with its id and start, else a new one.
    pub(crate) fn new(
        stores: &Stores<'_>,
        load: &FileLoad<'_>,
        mode: LoadMode,
        resume: Option<Resume>,
    ) -> Self {
        let (load_id, extracted_at, resumed) = match resume {
            Some(resume) => (resume.load_id, resume.extracted_at, Some(resume.files)),
            None => (
                crate::new_load_id(stores.clock, stores.random),
                stores.clock.now(),
                None,
            ),
        };
        Self {
            source: load.source.name.clone(),
            table: load.table.name.clone(),
            load_id,
            extracted_at,
            mode,
            resumed,
        }
    }

    /// The metadata of its rows.
    pub(crate) fn metadata(&self) -> Metadata {
        Metadata {
            load_id: self.load_id.clone(),
            extracted_at: micros(self.extracted_at),
        }
    }

    /// Its row of `ops.loads`, ending now.
    pub(crate) fn record(&self, stores: &Stores<'_>, rows: i64, result: LoadResult) -> LoadRecord {
        let elapsed = micros(stores.clock.now()).saturating_sub(micros(self.extracted_at));
        LoadRecord {
            load_id: self.load_id.clone(),
            source: self.source.clone(),
            table: self.table.clone(),
            mode: self.mode,
            rows,
            watermark_before: None,
            watermark_after: None,
            started_at: self.extracted_at,
            duration_ms: elapsed.max(0) / 1_000,
            result,
            error_code: None,
            deletes_checked_at: None,
        }
    }

    /// Writes its `ops.load_files` rows `files`, its `ops.raw_columns` rows `given` and its
    /// `ops.loads` row, `ok`, in one commit of the ops store (MG-REQ-0455.4, MG-REQ-0458).
    pub(crate) fn register(
        &self,
        stores: &mut Stores<'_>,
        rows: i64,
        files: &[FileRecord],
        given: &[RawColumn],
    ) -> Result<VersionRef, RawError> {
        let record = self.record(stores, rows, LoadResult::Ok);
        let load = [self.load_id.as_str(), &self.source, &self.table];
        stage_files((stores.ops, stores.witness), load, files).map_err(RawError::Registry)?;
        stage_names((stores.ops, stores.witness), load, given).map_err(RawError::Registry)?;
        checked_record_load(stores.ops, stores.witness, &record).map_err(RawError::Registry)
    }
}

/// The latest load of `history` with no row in `ops.loads`, by `_extracted_at` then load id,
/// with the files it committed (MG-REQ-0418.2).
pub(crate) fn unfinished(
    history: &RecordBatch,
    recorded: &BTreeSet<String>,
) -> Result<Option<Resume>, RawError> {
    let rows = |error| RawError::Rows {
        table: "__changes".to_owned(),
        error,
    };
    let ids = texts(history, METADATA[0]).map_err(rows)?;
    let files = texts(history, FILE_COLUMNS[0]).map_err(rows)?;
    let at = history
        .column_by_name(METADATA[1])
        .map(|column| cast(column, &DataType::Timestamp(TimeUnit::Microsecond, None)))
        .transpose()
        .map_err(rows)?;
    let at = at
        .as_ref()
        .map(|at| at.as_primitive::<TimestampMicrosecondType>().clone());
    let mut latest: Option<(i64, String)> = None;
    for (index, id) in ids.iter().enumerate() {
        let Some(id) = id.as_ref().filter(|id| !recorded.contains(*id)) else {
            continue;
        };
        let when = at
            .as_ref()
            .filter(|at| !at.is_null(index))
            .map_or(i64::MIN, |at| at.value(index));
        if latest
            .as_ref()
            .is_none_or(|known| (when, id) > (known.0, &known.1))
        {
            latest = Some((when, id.clone()));
        }
    }
    let Some((when, load_id)) = latest else {
        return Ok(None);
    };
    let committed = ids
        .iter()
        .zip(&files)
        .filter(|(id, _)| id.as_deref() == Some(load_id.as_str()))
        .filter_map(|(_, file)| file.clone())
        .collect();
    Ok(Some(Resume {
        load_id,
        extracted_at: Timestamp::from_unix_nanos(i128::from(when) * 1_000),
        files: committed,
    }))
}

/// Records `step` as failed with the code of `error` when it committed nothing, or when a
/// file gave a key twice, and returns `error`. A load that committed a file stays unfinished,
/// for the next load to resume (MG-REQ-0418.2, MG-REQ-0514.1, MG-REQ-0518.3).
pub(crate) fn fail(
    stores: &mut Stores<'_>,
    step: &FileStep,
    committed: bool,
    error: FileLoadError,
) -> FileLoadError {
    let repeated = matches!(error, FileLoadError::Raw(RawError::RepeatedKey { .. }));
    if (committed && !repeated) || matches!(error, FileLoadError::Cancelled) {
        return error;
    }
    let mut record = step.record(stores, 0, LoadResult::Failed);
    record.error_code = error.code().map(str::to_owned);
    // The failure of the load is the error reported; its row is a best effort.
    checked_record_load(stores.ops, stores.witness, &record).ok();
    error
}
