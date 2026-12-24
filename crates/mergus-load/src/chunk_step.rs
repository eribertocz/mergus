//! The last commit of a load by chunks and its row of `ops.loads` (MG-REQ-0413,
//! MG-REQ-0415.3, MG-REQ-0418.1), and the row of a load that failed before any commit.

use std::collections::{BTreeMap, BTreeSet};

use arrow::array::RecordBatch;
use arrow::datatypes::SchemaRef;
use mergus_adapter::VersionRef;
use mergus_ports::Timestamp;
use mergus_source::{IncrementalReader, LateRows};

use crate::RawError;
use crate::chunk_finish::{Target, last_commit, live_rows, load_rows};
use crate::chunk_load::{LoadOutcome, Stores, TableLoad, rows_error};
use crate::chunk_names::Named;
use crate::file_names::stage_names;
use crate::load_error::LoadError;
use crate::raw_rows::Metadata;
use crate::registry::{LoadMode, LoadRecord, LoadResult, checked_record_load, micros};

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
    /// When the last `compare` of the table ran: the latest non-NULL `deletes_checked_at`.
    pub(crate) checked: Option<Timestamp>,
    /// Whether it resumes an unfinished load.
    pub(crate) resumed: bool,
    /// The name each raw column of the table holds by `ops.raw_columns` (MG-REQ-0408).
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
    pub(crate) raw_version: Option<VersionRef>,
    /// Whether raw holds every column of its rows, each of its type.
    pub(crate) held: bool,
    /// The rows read, those committed before a resume included (MG-REQ-0514).
    pub(crate) read: i64,
    /// The keys of the chunk read last, to find one read twice (MG-REQ-0518.3): each chunk
    /// starts after the largest key of the one before it.
    pub(crate) seen: BTreeSet<arrow::row::OwnedRow>,
}

/// Ends the load of `step`: appends the deletes of a due `compare` to `changes` and changes
/// the rows of `current` whose keys the load touched, in the same commit, then records the
/// load in `ops.loads` with its watermark (MG-REQ-0418.1, MG-REQ-0413, MG-REQ-0460.4).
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
        return recorded(stores, reader, step, progress.raw_version, None, ended);
    };
    let unchanged = progress.held && !step.resumed && progress.raw_version == step.load.raw_version;
    let target = Target {
        changes,
        current,
        unchanged,
        version: progress.raw_version,
        source,
        schema,
    };
    let highest = highest(stores, reader, step, &target)?;
    let compare = reader.compare_due(step.checked, step.extracted_at);
    let (raw_version, late) = match last_commit(stores, reader, step, &target, compare) {
        Ok(ended) => ended,
        Err(error) => return Err(record_failed(stores, step, true, error)),
    };
    ended.checked = compare.then_some(step.extracted_at);
    ended.late = late;
    recorded(stores, reader, step, Some(raw_version), highest, ended)
}

/// Records the unfinished load of `step`, whose last commit was made: only its `ops.loads`
/// row was missing (MG-REQ-0418.2). Whether it compared is known again from its
/// `_extracted_at` and the last compare.
pub(crate) fn record_only(
    stores: &mut Stores<'_>,
    reader: &mut IncrementalReader<'_>,
    step: &Step<'_>,
    changes: &str,
) -> Result<LoadOutcome, LoadError> {
    let compare = reader.compare_due(step.checked, step.extracted_at);
    let read = reader.rows_through(None)?;
    let ended = Ended {
        read,
        checked: compare.then_some(step.extracted_at),
        late: None,
    };
    let raw_version = step.load.raw_version.clone();
    let empty: SchemaRef = std::sync::Arc::new(arrow::datatypes::Schema::empty());
    let target = Target {
        changes,
        current: changes,
        unchanged: false,
        version: raw_version.clone(),
        source: std::sync::Arc::clone(&empty),
        schema: empty,
    };
    let highest = highest(stores, reader, step, &target)?;
    recorded(stores, reader, step, raw_version, highest, ended)
}

/// The row with the largest incremental value among the rows of the load of `step` that were
/// read from the source: all but the deletes of a `compare`, which carry the last known
/// values. With `column:<name>` a delete was read; with another policy every delete comes
/// from a `compare` (MG-REQ-0412.1).
fn highest(
    stores: &Stores<'_>,
    reader: &IncrementalReader<'_>,
    step: &Step<'_>,
    target: &Target<'_>,
) -> Result<Option<RecordBatch>, LoadError> {
    if step.load.table.incremental.is_none() {
        return Ok(None);
    }
    let reads_deletes = matches!(
        reader.options().deletes,
        mergus_source::DeletePolicy::Column(_)
    );
    let mut highest = None;
    for batch in load_rows(stores, step, target)?.into_iter().flatten() {
        let mut batch = crate::raw_reads::read(batch)?;
        if !reads_deletes {
            batch = live_rows(&batch).map_err(|error| rows_error(step.load, error))?;
        }
        highest = reader.highest(highest, &batch)?;
    }
    Ok(highest)
}

/// How a load ended, for its `ops.loads` row.
struct Ended {
    /// The rows read (MG-REQ-0514).
    read: i64,
    /// Its `_extracted_at` when it compared, else `None` (MG-REQ-0415.3).
    checked: Option<Timestamp>,
    /// The very late rows its compare found.
    late: Option<LateRows>,
}

/// Records the finished load of `step` in `ops.loads`, in one commit with the raw columns it
/// added in `ops.raw_columns` (MG-REQ-0408), with the incremental value of `highest` as
/// `watermark_after`, or the previous watermark without one (MG-REQ-0412.1, MG-REQ-0413).
fn recorded(
    stores: &mut Stores<'_>,
    reader: &mut IncrementalReader<'_>,
    step: &Step<'_>,
    raw_version: Option<VersionRef>,
    highest: Option<RecordBatch>,
    ended: Ended,
) -> Result<LoadOutcome, LoadError> {
    let watermark = match highest {
        Some(row) => reader.watermark(&[row])?,
        None => None,
    };
    let watermark = watermark.or_else(|| step.before.clone());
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
    stage_names((&mut *stores.ops, stores.witness), load, named).map_err(RawError::Registry)?;
    let ops_version =
        checked_record_load(stores.ops, stores.witness, &record).map_err(RawError::Registry)?;
    let mut outcome = outcome(step, raw_version, ops_version, ended.read, watermark);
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
    if committed {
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
    // The failure of the load is the error reported; its row is a best effort.
    checked_record_load(stores.ops, stores.witness, &record).ok();
    error
}

/// The row of `ops.loads` of `step`, ending now.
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
    raw_version: Option<VersionRef>,
    ops_version: VersionRef,
    rows: i64,
    watermark: Option<String>,
) -> LoadOutcome {
    LoadOutcome {
        load_id: step.load_id.clone(),
        resumed: step.resumed,
        raw_version,
        ops_version,
        rows,
        watermark,
        late: None,
        renumbered: Vec::new(),
        held: Vec::new(),
        passed: Vec::new(),
    }
}
