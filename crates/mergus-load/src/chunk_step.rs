//! The commit of a load by chunks, with its row of `mergus.loads` (MG-REQ-0413, MG-REQ-0415.3,
//! MG-REQ-0469), and the row of a load that failed.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use arrow::datatypes::SchemaRef;
use mergus_adapter::{AdapterError, VersionRef};
use mergus_ports::{CancelToken, Timestamp};
use mergus_source::{IncrementalReader, LateRows};

use crate::RawError;
use crate::chunk_finish::{Target, last_rows};
use crate::chunk_load::{LoadOutcome, Stores, TableLoad};
use crate::chunk_names::Named;
use crate::file_names::stage_names;
use crate::load_error::LoadError;
use crate::parts::Parts;
use crate::raw_rows::Metadata;
use crate::registry::{LoadMode, LoadRecord, LoadResult, micros, write_record};

/// The load in progress.
pub(crate) struct Step<'a> {
    /// The table to load.
    pub(crate) load: &'a TableLoad<'a>,
    /// Its load id.
    pub(crate) load_id: String,
    /// Its `_extracted_at`.
    pub(crate) extracted_at: Timestamp,
    /// The `watermark_after` of the table's last recorded load.
    pub(crate) before: Option<String>,
    /// The bound of the load, its `watermark_after`: the largest incremental value the source
    /// held when it began; `None` without one (MG-REQ-0465).
    pub(crate) bound: Option<String>,
    /// The rows of that load.
    pub(crate) last_rows: Option<u64>,
    /// The bytes it is estimated to keep in the work folder (MG-REQ-0469.5).
    pub(crate) room: u64,
    /// The hash of what its declaration reads.
    pub(crate) what: String,
    /// The last load of the table that ended well.
    pub(crate) after: Option<String>,
    /// When the last `compare` of the table ran: the latest non-NULL `deletes_checked_at`.
    pub(crate) checked: Option<Timestamp>,
    /// Whether it goes on from the parts of an unfinished load (MG-REQ-0469.2).
    pub(crate) resumed: bool,
    /// Whether `mergus.loads` holds its row already, as a load that failed.
    pub(crate) known: bool,
    /// What it read and is not in the store yet.
    pub(crate) parts: RefCell<Parts<'a>>,
    /// The name each raw column of the table holds by `mergus.raw_columns` (MG-REQ-0408).
    pub(crate) held: BTreeMap<String, String>,
    /// The raw names the load gives, once its read is open.
    pub(crate) named: Named,
}

impl Step<'_> {
    /// The metadata columns of the load's rows (MG-REQ-0512).
    pub(crate) fn metadata(&self) -> Metadata {
        Metadata {
            load_id: self.load_id.clone(),
            extracted_at: micros(self.extracted_at),
        }
    }
}

/// The source schema and the raw schema of a load that read a schema.
pub(crate) type Shape = (SchemaRef, SchemaRef);

/// What the chunks of a load did.
pub(crate) struct Progress {
    /// The shape of its rows; `None` when no row and no current table gave a schema.
    pub(crate) shape: Option<Shape>,
    /// Whether raw holds every column of its rows, each of its type.
    pub(crate) held: bool,
    /// The rows read, those of the parts it goes on from included (MG-REQ-0514).
    pub(crate) read: i64,
    /// The keys of the chunk read last, to find one read twice (MG-REQ-0518.3): each chunk
    /// starts after the largest key of the one before it.
    pub(crate) seen: BTreeSet<arrow::row::OwnedRow>,
}

/// Ends the load of `step`: appends its rows and the deletes of a due `compare` to `changes`,
/// changes the rows of `current` whose keys the load touched, and records the load in
/// `mergus.loads` with its watermark, all in one commit (MG-REQ-0469, MG-REQ-0413,
/// MG-REQ-0460.4, MG-REQ-0542.1).
pub(crate) fn finish(
    stores: &mut Stores<'_>,
    reader: &mut IncrementalReader<'_>,
    step: &Step<'_>,
    progress: Progress,
    (changes, current): (&str, &str),
) -> Result<LoadOutcome, LoadError> {
    let mut ended = Ended {
        read: progress.read,
        checked: None,
        late: None,
    };
    let Some((source, schema)) = progress.shape else {
        ended.read = 0;
        return recorded(stores, step, ended).map_err(|error| record_failed(stores, step, error));
    };
    let unchanged = progress.held && step.parts.borrow().is_empty();
    let target = Target {
        changes,
        current,
        unchanged,
        source,
        schema,
    };
    let compare = reader.compare_due(step.checked, step.extracted_at);
    ended.late = last_rows(stores, reader, step, &target, compare)
        .map_err(|error| record_failed(stores, step, error))?;
    ended.checked = compare.then_some(step.extracted_at);
    recorded(stores, step, ended).map_err(|error| record_failed(stores, step, error))
}

/// How a load ended, for its `mergus.loads` row.
struct Ended {
    /// The rows read (MG-REQ-0514).
    read: i64,
    /// Its `_extracted_at` when it compared, else `None` (MG-REQ-0415.3).
    checked: Option<Timestamp>,
    /// The very late rows its compare found.
    late: Option<LateRows>,
}

/// Commits the rows of the finished load of `step` with its row of `mergus.loads` and the raw
/// columns it added in `mergus.raw_columns` (MG-REQ-0408), with its bound as `watermark_after`,
/// or the previous watermark without one (MG-REQ-0465.2, MG-REQ-0413).
fn recorded(
    stores: &mut Stores<'_>,
    step: &Step<'_>,
    ended: Ended,
) -> Result<LoadOutcome, LoadError> {
    let watermark = step.bound.clone().or_else(|| step.before.clone());
    let record = record(
        stores,
        step,
        ended.read,
        watermark.clone(),
        ended.checked,
        LoadResult::Ok,
    );
    let load = [record.load_id.as_str(), &record.source, &record.table];
    let named = &step.named.given;
    stage_names((&mut *stores.store, stores.witness), load, named).map_err(RawError::Registry)?;
    write(stores, step, &record).map_err(RawError::Registry)?;
    let version = stores.store.commit().map_err(RawError::Storage)?;
    // The load is in the store: parts that stay are those of a load that another followed, which
    // the next one deletes (MG-REQ-0469.4).
    step.parts.borrow_mut().clear().ok();
    let mut outcome = outcome(step, version, ended.read, watermark);
    outcome.late = ended.late;
    outcome.renumbered.clone_from(&step.named.renumbered);
    Ok(outcome)
}

/// Writes `record`, the row of the load of `step`, in place of the one that says that it failed
/// before, when there is one: a load has one row (MG-REQ-0542.1).
fn write(
    stores: &mut Stores<'_>,
    step: &Step<'_>,
    record: &LoadRecord,
) -> Result<(), AdapterError> {
    let failed = step.load.version.as_ref().filter(|_| step.known);
    write_record(stores.store, stores.witness, (record, failed))
}

/// Records `step` as failed with the code of `error`, and returns `error`. Its parts stay for the
/// next load to go on from (MG-REQ-0469.2), unless they hold a key twice or cannot be read: the
/// next load begins again. A load that was cancelled did not fail.
pub(crate) fn record_failed(
    stores: &mut Stores<'_>,
    step: &Step<'_>,
    error: LoadError,
) -> LoadError {
    // The failure of the load is the error reported, here and below; what it had written and
    // not committed is forgotten, or nothing more is committed.
    if error.spoils_parts() {
        step.parts.borrow_mut().clear().ok();
    }
    let cancelled = stores.cancel.is_some_and(CancelToken::is_cancelled);
    if stores.store.discard().is_err() || cancelled || matches!(error, LoadError::Cancelled) {
        return error;
    }
    let mut record = record(
        stores,
        step,
        0,
        step.before.clone(),
        None,
        LoadResult::Failed,
    );
    record.error_code = error.code().map(str::to_owned);
    if write(stores, step, &record).is_ok() {
        stores.store.commit().ok();
    }
    error
}

/// The row of `mergus.loads` of `step`, ending now.
fn record(
    stores: &Stores<'_>,
    step: &Step<'_>,
    rows: i64,
    watermark: Option<String>,
    checked: Option<Timestamp>,
    result: LoadResult,
) -> LoadRecord {
    let load = step.load;
    let mode = if load.table.incremental.is_some() && step.before.is_some() {
        LoadMode::Incremental
    } else {
        LoadMode::Full
    };
    let elapsed = micros(stores.clock.now()).saturating_sub(micros(step.extracted_at));
    LoadRecord {
        load_id: step.load_id.clone(),
        source: load.source.name.clone(),
        table: load.table.name.clone(),
        mode,
        rows,
        watermark_before: step.before.clone(),
        watermark_after: watermark,
        started_at: step.extracted_at,
        duration_ms: elapsed.max(0) / 1_000,
        result,
        error_code: None,
        deletes_checked_at: checked,
    }
}

/// The outcome of `step`.
fn outcome(
    step: &Step<'_>,
    version: VersionRef,
    rows: i64,
    watermark: Option<String>,
) -> LoadOutcome {
    LoadOutcome {
        load_id: step.load_id.clone(),
        resumed: step.resumed,
        version,
        rows,
        watermark,
        late: None,
        renumbered: Vec::new(),
        held: Vec::new(),
        passed: Vec::new(),
    }
}
