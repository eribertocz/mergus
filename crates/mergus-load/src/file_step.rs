//! The load id, start and mode of a file load, the unfinished load it resumes
//! (MG-REQ-0453.4), and its failure (MG-REQ-0514.1).

use std::collections::{BTreeMap, BTreeSet};

use mergus_adapter::{BatchStream, VersionRef};
use mergus_ports::Timestamp;
use mergus_source::RawColumn;

use crate::chunk_rows::{extracted_at, load_ids};
use crate::file_current::texts;
use crate::file_error::FileLoadError;
use crate::file_load::FileLoad;
use crate::file_names::stage_names;
use crate::file_registry::{FileRecord, stage_files};
use crate::file_rows::FILE_COLUMNS;
use crate::raw_reads::read;
use crate::raw_rows::Metadata;
use crate::registry::{micros, record_load, write_record};
use crate::{LoadMode, LoadRecord, LoadResult, RawError, Stores};

/// The files whose rows a load committed, with the number of their rows.
pub(crate) type Committed = BTreeMap<String, i64>;

/// A load of `__changes` with no row in `mergus.loads`, and the files it committed.
#[derive(Clone, Debug)]
pub(crate) struct Resume {
    /// Its load id.
    pub(crate) load_id: String,
    /// Its `_extracted_at`.
    pub(crate) extracted_at: Timestamp,
    /// The files whose rows it committed, with the number of their rows.
    pub(crate) files: Committed,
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
    pub(crate) resumed: Option<Committed>,
}

impl FileStep {
    /// The step of `load`: the unfinished load `resume` with its id and start, else a new one,
    /// after `last`, the last recorded load of the table.
    pub(crate) fn new(
        stores: &Stores<'_>,
        load: &FileLoad<'_>,
        mode: LoadMode,
        (resume, last): (Option<Resume>, &str),
    ) -> Self {
        let (load_id, extracted_at, resumed) = match resume {
            Some(resume) => (resume.load_id, resume.extracted_at, Some(resume.files)),
            None => (
                crate::registry::load_id_after(stores.clock, stores.random, last),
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

    /// Its row of `mergus.loads`, ending now.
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

    /// Writes its `mergus.load_files` rows `files`, its `mergus.raw_columns` rows `given` and
    /// its `mergus.loads` row, `ok`, and commits them with its last rows (MG-REQ-0455.4,
    /// MG-REQ-0458, MG-REQ-0542.1).
    pub(crate) fn register(
        &self,
        stores: &mut Stores<'_>,
        rows: i64,
        files: &[FileRecord],
        given: &[RawColumn],
    ) -> Result<VersionRef, RawError> {
        let record = self.record(stores, rows, LoadResult::Ok);
        let load = [self.load_id.as_str(), &self.source, &self.table];
        stage_files((stores.store, stores.witness), load, files).map_err(RawError::Registry)?;
        stage_names((stores.store, stores.witness), load, given).map_err(RawError::Registry)?;
        write_record(stores.store, stores.witness, &record).map_err(RawError::Registry)?;
        Ok(stores.store.commit()?)
    }
}

/// The latest load of `rows`, those of `__changes` after the last recorded load, with no row
/// in `mergus.loads`, by `_extracted_at` then load id, with the files it committed
/// (MG-REQ-0418.2).
pub(crate) fn unfinished(
    rows: BatchStream,
    recorded: &BTreeSet<String>,
) -> Result<Option<Resume>, RawError> {
    let failed = |error| RawError::Rows {
        table: "__changes".to_owned(),
        error,
    };
    let mut loads: BTreeMap<(i64, String), Committed> = BTreeMap::new();
    for batch in rows {
        let batch = read(batch)?;
        let ids = load_ids(&batch).map_err(failed)?;
        let files = texts(&batch, FILE_COLUMNS[0]).map_err(failed)?;
        let at = extracted_at(&batch).map_err(failed)?;
        for (row, (id, file)) in ids.into_iter().zip(files).enumerate() {
            if recorded.contains(&id) {
                continue;
            }
            let committed = loads.entry((at[row], id)).or_default();
            if let Some(file) = file {
                *committed.entry(file).or_default() += 1;
            }
        }
    }
    Ok(loads.pop_last().map(|((micros, load_id), files)| Resume {
        load_id,
        extracted_at: Timestamp::from_unix_nanos(i128::from(micros) * 1_000),
        files,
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
    // The failure of the load is the error reported, here and below; what it had written and
    // not committed is forgotten, or nothing more is committed.
    let discarded = stores.store.discard();
    let repeated = matches!(error, FileLoadError::Raw(RawError::RepeatedKey { .. }));
    if discarded.is_err() || (committed && !repeated) || matches!(error, FileLoadError::Cancelled) {
        return error;
    }
    let mut record = step.record(stores, 0, LoadResult::Failed);
    record.error_code = error.code().map(str::to_owned);
    record_load(stores.store, stores.witness, &record).ok();
    error
}
