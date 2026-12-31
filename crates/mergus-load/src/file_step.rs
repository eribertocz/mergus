//! The load id, start and mode of a file load, the files an unfinished load it goes on from kept
//! (MG-REQ-0453.4), and its failure (MG-REQ-0514.1).

use std::cell::RefCell;

use arrow::array::RecordBatch;
use mergus_adapter::{AdapterError, VersionRef};
use mergus_ports::{CancelToken, PortError, Timestamp};
use mergus_source::RawColumn;

use crate::file_error::FileLoadError;
use crate::file_load::FileLoad;
use crate::file_names::stage_names;
use crate::file_registry::{FileRecord, stage_files};
use crate::parts::{Begun, PartFiles, Parts, what_is_read};
use crate::raw_rows::Metadata;
use crate::registry::{micros, write_record};
use crate::registry_read::TableLoads;
use crate::{LoadMode, LoadRecord, LoadResult, RawError, Stores};

/// The identity of one file load, with the files it read.
pub(crate) struct FileStep<'a> {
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
    /// Whether it goes on from the files an unfinished load read.
    pub(crate) resumed: bool,
    /// The files read, which are not in the store yet (MG-REQ-0469.1).
    pub(crate) parts: RefCell<Parts<'a>>,
    /// The latest version of the store, when `mergus.loads` holds there the row of this load, as
    /// one that failed.
    known: Option<VersionRef>,
    /// The hash of what its declaration reads.
    what: String,
    /// The last load of the table that ended well.
    after: Option<String>,
}

impl<'a> FileStep<'a> {
    /// The step of `load` after `loads`, those of its table: the unfinished load whose files the
    /// work folder keeps, with its id and start, else a new one (MG-REQ-0453.4).
    pub(crate) fn new(
        stores: &Stores<'_>,
        kept: PartFiles<'a>,
        load: &FileLoad<'_>,
        (mode, loads): (LoadMode, &TableLoads),
    ) -> Result<Self, PortError> {
        let (source, table) = (load.source.name.clone(), load.table.name.clone());
        let after = loads.ok_order.last().map(|(_, load_id)| load_id.clone());
        let what = what_is_read(load.source, &table, load.pii_key);
        let mut parts = Parts::open(kept, &source, &table);
        let resumed = parts.resumed(&what, after.as_deref())?.cloned();
        let (load_id, extracted_at) = match &resumed {
            Some(begun) => (
                begun.load_id.clone(),
                Timestamp::from_unix_nanos(i128::from(begun.extracted_at) * 1_000),
            ),
            None => {
                let last = loads.recorded.last().cloned().unwrap_or_default();
                let load_id = crate::registry::load_id_after(stores.clock, stores.random, &last);
                (load_id, stores.clock.now())
            }
        };
        let known = load.version.clone();
        Ok(Self {
            source,
            table,
            known: known.filter(|_| loads.recorded.contains(&load_id)),
            load_id,
            extracted_at,
            mode,
            resumed: resumed.is_some(),
            parts: RefCell::new(parts),
            what,
            after,
        })
    }

    /// Keeps `rows`, those of the file `path` whose bytes have the hash `hash`, until the load is
    /// in the store; the first file says what the load is.
    pub(crate) fn keep(&self, path: (&str, &str), rows: &RecordBatch) -> Result<(), PortError> {
        let mut parts = self.parts.borrow_mut();
        if parts.begun().is_none() {
            parts.begin(Begun {
                load_id: self.load_id.clone(),
                extracted_at: micros(self.extracted_at),
                what: self.what.clone(),
                after: self.after.clone(),
                ..Begun::default()
            })?;
        }
        parts.add_file(path, rows)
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
        self.write(stores, &record).map_err(RawError::Registry)?;
        let version = stores.store.commit()?;
        // The load is in the store: parts that stay are those of a load that another followed,
        // which the next one deletes (MG-REQ-0469.4).
        self.parts.borrow_mut().clear().ok();
        Ok(version)
    }

    /// Writes `record`, its row of `mergus.loads`, in place of the one that says that it failed
    /// before, when there is one: a load has one row (MG-REQ-0542.1).
    fn write(&self, stores: &mut Stores<'_>, record: &LoadRecord) -> Result<(), AdapterError> {
        write_record(stores.store, stores.witness, (record, self.known.as_ref()))
    }
}

/// Records `step` as failed with the code of `error`, and returns `error`. The files it read stay
/// for the next load to go on from (MG-REQ-0453.4), unless one gave a key twice or they cannot be
/// read back. A load that was cancelled did not fail (MG-REQ-0514.1, MG-REQ-0518.3).
pub(crate) fn fail(
    stores: &mut Stores<'_>,
    step: &FileStep<'_>,
    error: FileLoadError,
) -> FileLoadError {
    // The failure of the load is the error reported, here and below; what it had written and
    // not committed is forgotten, or nothing more is committed.
    if error.spoils_parts() {
        step.parts.borrow_mut().clear().ok();
    }
    let cancelled = stores.cancel.is_some_and(CancelToken::is_cancelled);
    if stores.store.discard().is_err() || cancelled || matches!(error, FileLoadError::Cancelled) {
        return error;
    }
    let mut record = step.record(stores, 0, LoadResult::Failed);
    record.error_code = error.code().map(str::to_owned);
    if step.write(stores, &record).is_ok() {
        stores.store.commit().ok();
    }
    error
}
