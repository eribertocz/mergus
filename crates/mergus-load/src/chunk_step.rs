//! The last commit of a load by chunks, with its row of `mergus.loads` (MG-REQ-0413,
//! MG-REQ-0415.3, MG-REQ-0418.1), and the row of a load that failed before any commit.

use std::collections::{BTreeMap, BTreeSet};

use arrow::datatypes::SchemaRef;
use mergus_adapter::VersionRef;
use mergus_ports::Timestamp;
use mergus_source::{IncrementalReader, LateRows};

use crate::RawError;
use crate::chunk_finish::{Target, last_rows};
use crate::chunk_load::{LoadOutcome, Stores, TableLoad};
use crate::chunk_names::Named;
use crate::file_names::stage_names;
use crate::load_error::LoadError;
use crate::raw_rows::Metadata;
use crate::registry::{LoadMode, LoadRecord, LoadResult, micros, record_load, write_record};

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
    /// When the last `compare` of the table ran: the latest non-NULL `deletes_checked_at`.
    pub(crate) checked: Option<Timestamp>,
    /// Whether it resumes an unfinished load.
    pub(crate) resumed: bool,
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
    /// The latest version of raw.
    pub(crate) version: Option<VersionRef>,
    /// Whether raw holds every column of its rows, each of its type.
    pub(crate) held: bool,
    /// The rows read, those committed before a resume included (MG-REQ-0514).
    pub(crate) read: i64,
    /// The keys of the chunk read last, to find one read twice (MG-REQ-0518.3): each chunk
    /// starts after the largest key of the one before it.
    pub(crate) seen: BTreeSet<arrow::row::OwnedRow>,
}

/// Ends the load of `step`: appends the deletes of a due `compare` to `changes` and changes
/// the rows of `current` whose keys the load touched, and records the load in `mergus.loads`
/// with its watermark, all in one commit (MG-REQ-0418.1, MG-REQ-0413, MG-REQ-0460.4,
/// MG-REQ-0542.1).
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
        return recorded(stores, step, ended);
    };
    let unchanged = progress.held && !step.resumed && progress.version == step.load.version;
    let target = Target {
        changes,
        current,
        unchanged,
        version: progress.version,
        source,
        schema,
    };
    let compare = reader.compare_due(step.checked, step.extracted_at);
    ended.late = last_rows(stores, reader, step, &target, compare)
        .map_err(|error| record_failed(stores, step, true, error))?;
    ended.checked = compare.then_some(step.extracted_at);
    recorded(stores, step, ended).map_err(|error| record_failed(stores, step, true, error))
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
    write_record(stores.store, stores.witness, &record).map_err(RawError::Registry)?;
    let version = stores.store.commit().map_err(RawError::Storage)?;
    let mut outcome = outcome(step, version, ended.read, watermark);
    outcome.late = ended.late;
    outcome.renumbered.clone_from(&step.named.renumbered);
    Ok(outcome)
}

/// Records `step` as failed with the code of `error` when it committed nothing, and returns
/// `error`. A load that committed a chunk stays unfinished, for the next load to resume
/// (MG-REQ-0418.2).
pub(crate) fn record_failed(
    stores: &mut Stores<'_>,
    step: &Step<'_>,
    committed: bool,
    error: LoadError,
) -> LoadError {
    // The failure of the load is the error reported, here and below; what it had written and
    // not committed is forgotten, or nothing more is committed.
    let discarded = stores.store.discard();
    if committed || discarded.is_err() {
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
    record_load(stores.store, stores.witness, &record).ok();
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
