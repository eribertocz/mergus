//! An incremental load of one table by chunks: each chunk is a commit to `__changes`, the
//! last commit rewrites the current table, and only then is the load recorded
//! (MG-REQ-0412, MG-REQ-0413, MG-REQ-0415, MG-REQ-0418, MG-REQ-0420).

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU32;
use std::sync::Arc;

use arrow::array::{RecordBatch, RecordBatchIterator};
use arrow::datatypes::{Schema, SchemaRef};
use arrow::error::ArrowError;
use mergus_adapter::{StorageAdapter, VersionRef, WriteMode};
use mergus_ports::{Clock, Random};
use mergus_project::Source;
use mergus_security::{PiiKey, Witness};
use mergus_source::{
    AttachedSource, DeclaredTable, IncrementalReader, LateRows, Renumbered, Start,
};

use crate::chunk_names::{Named, name_columns};
use crate::chunk_rows::{Unfinished, finalized, finished, read_or_none, rows_of, unfinished};
use crate::chunk_step::{Step, finish, record_failed, record_only};
use crate::file_names::recorded_names;
use crate::held::{Detector, HeldColumn, PassedColumn, required};
use crate::load_error::LoadError;
use crate::pii::TablePii;
use crate::raw_rows::METADATA;
use crate::registry_read::{TableLoads, table_loads};
use crate::{CancelToken, RAW_ALIAS, RawError};

/// The stores and ports a load writes through.
pub struct Stores<'a> {
    /// The storage adapter of raw.
    pub raw: &'a mut dyn StorageAdapter,
    /// The storage adapter of the ops zone, which holds `ops.loads`.
    pub ops: &'a mut dyn StorageAdapter,
    /// The wall clock: `_extracted_at` and the duration of the load.
    pub clock: &'a dyn Clock,
    /// The bits of a new load id.
    pub random: &'a dyn Random,
    /// The run's cancel token, checked before each chunk after the first; `None` never
    /// cancels.
    pub cancel: Option<&'a CancelToken>,
    /// The witness of the secret values the process read, which checks every row written to
    /// ops (MG-REQ-0145); `None` checks nothing.
    pub witness: Option<&'a Witness>,
}

/// One table to load.
#[derive(Clone, Debug)]
pub struct TableLoad<'a> {
    /// The source, as `mergus-project` validated it.
    pub source: &'a Source,
    /// The declared table.
    pub table: &'a DeclaredTable,
    /// The rows of one keyset chunk (MG-REQ-0417); `None` reads the table in one statement.
    pub chunk_rows: Option<NonZeroU32>,
    /// The latest version of raw; `None` before its first commit.
    pub raw_version: Option<VersionRef>,
    /// The latest version of the ops store; `None` before its first commit.
    pub ops_version: Option<VersionRef>,
    /// The key of pseudonyms, resolved once for the run; `None` when no decision
    /// pseudonymizes (MG-REQ-1033.1).
    pub pii_key: Option<&'a PiiKey>,
}

/// What a load did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadOutcome {
    /// The load id, that of the unfinished load it resumed if any (MG-REQ-0418.2).
    pub load_id: String,
    /// Whether it resumed an unfinished load.
    pub resumed: bool,
    /// The latest version of raw after the load.
    pub raw_version: Option<VersionRef>,
    /// The version of the commit of its `ops.loads` row.
    pub ops_version: VersionRef,
    /// The rows it appended to `__changes`, deletes included.
    pub rows: i64,
    /// Its `watermark_after`.
    pub watermark: Option<String>,
    /// The very late rows a `compare` found, a warning (MG-REQ-0420).
    pub late: Option<LateRows>,
    /// The columns stored under a numbered raw name, each a report line (MG-REQ-0408).
    pub renumbered: Vec<Renumbered>,
    /// The new columns that look personal, held out of raw: each an `MG-1008` warning
    /// (MG-REQ-0406.2).
    pub held: Vec<HeldColumn>,
    /// The new columns that passed the PII detector, each a report line (MG-REQ-0406.3).
    pub passed: Vec<PassedColumn>,
}

/// Loads `load.table` from `attached` into raw by chunks, and records it in `ops.loads`.
///
/// - The read starts at `watermark − overlap` of the last recorded load (MG-REQ-0412). Each
///   chunk appends to `__changes` the rows that differ from the current row of their key
///   (MG-REQ-0412.3) and the rows the delete column marks deleted (MG-REQ-0415.2), with the
///   load's `_load_id` and `_extracted_at`, in a commit of its own; the read moves past a
///   chunk only once it is committed (MG-REQ-0418.1).
/// - The last commit appends the deletes a due `compare` found (MG-REQ-0415.3) and rewrites
///   the current table from the load's rows. Only then is the `ops.loads` row written, with
///   the largest incremental value of the load's committed rows as `watermark_after`
///   (MG-REQ-0412.1, MG-REQ-0413).
/// - A load id of `__changes` with no `ops.loads` row is resumed with the same id, after its
///   largest key, when the table has a `key`; without one it is ignored and the table read
///   again whole (MG-REQ-0418.2, MG-REQ-0418.3).
///
/// - The `[pii]` decisions of the table apply from the first load (MG-REQ-1031): a blocked
///   column is not read, a pseudonymized one is read as DuckDB's `VARCHAR` and its values
///   replaced by their pseudonyms with `load.pii_key` (MG-REQ-1033) before raw is written.
///   A decided column the source lacks stops the table: `MG-1005`, or `MG-0405` for a
///   column of the last load.
/// - A column raw does not have, with no decision, passes through the PII detector
///   (MG-REQ-0406, MG-REQ-1031.2): one its name flags is not read; otherwise the first 100
///   non-null values the load reads are its sample, taken before the first chunk is written,
///   and one its sample flags is removed from every chunk. Each column held is an `MG-1008`
///   warning of the outcome; each that passes a report line, but at the table's first load.
///
/// A load that fails before any commit is recorded as `failed` with its code; one that fails
/// later is left unfinished for the next load to resume, not recorded as failed
/// (MG-REQ-0418.2), except a repeated key, recorded `failed` with `MG-0504` (MG-REQ-0518.3).
/// When the resumed load had made its last commit, only its `ops.loads` row is written.
///
/// # Errors
///
/// - [`LoadError::Source`] when the source cannot be read, `MG-0411` and `MG-0413` among them;
/// - [`LoadError::Raw`] when raw or `ops.loads` cannot be read or written.
pub fn load_table(
    stores: &mut Stores<'_>,
    attached: &mut AttachedSource,
    load: &TableLoad<'_>,
) -> Result<LoadOutcome, LoadError> {
    let names = load.table.raw(&load.source.name);
    let changes = in_catalog(&names.changes);
    let current = in_catalog(&names.current);
    let (mut step, resume) = prepare(stores, load, &changes)?;
    let current_rows = read_or_none(stores.raw, &current, load.raw_version.as_ref())?;
    let prior = resume.as_ref().map(|resume| resume.rows.clone());
    let done = match &prior {
        Some(prior) => finalized(current_rows.as_ref(), prior, &step.load_id, &load.table.key)
            .map_err(|error| rows_error(load, error))?,
        None => false,
    };
    let start = Start {
        chunk_rows: load.chunk_rows,
        watermark: step.before.clone(),
        resume_after: resume.as_ref().map(|resume| resume.last.clone()),
    };
    let held = step.held.clone();
    let current_ref = (current_rows.as_ref(), &held);
    let (mut reader, pii, mut detector) = open_reader(attached, load, start, current_ref)
        .map_err(|error| record_failed(stores, &step, step.resumed, error))?;
    let skipped = [pii.blocked(), detector.named()].concat();
    step.named = name_columns(&mut reader, &load.table.name, current_ref, &skipped);
    if let (true, Some(prior)) = (done, &prior) {
        // The last commit was made before the crash: only the registry row is missing
        // (MG-REQ-0418.2).
        let outcome = record_only(stores, &mut reader, &step, prior)?;
        return Ok(reported(outcome, detector));
    }
    // The rows a resumed load read before it was interrupted (MG-REQ-0514).
    let last = resume.as_ref().map(|resume| &resume.last);
    let already = match last.map(|last| reader.rows_through(Some(last))).transpose() {
        Ok(already) => already.unwrap_or(0),
        Err(error) => return Err(record_failed(stores, &step, true, error.into())),
    };
    let progress = crate::chunk_read::read_chunks(
        stores,
        (&mut reader, &pii, &mut detector),
        &step,
        current_rows.as_ref(),
        &changes,
        (prior, already),
    )?;
    let outcome = finish(stores, &mut reader, &step, progress, &changes, &current)?;
    Ok(reported(outcome, detector))
}

/// `outcome` with what `detector` reports (MG-REQ-0406.2, MG-REQ-0406.3).
fn reported(mut outcome: LoadOutcome, detector: Detector) -> LoadOutcome {
    let detected = detector.report();
    outcome.held = detected.held;
    outcome.passed = detected.passed;
    outcome
}

/// Opens the read of `load` at `start`, with the `[pii]` decisions of its table applied: the
/// decisions are read, and the key checked, before the source is; a decided column must be
/// in the source (MG-REQ-1031, MG-REQ-1033.1). The columns raw does not have pass through
/// the PII detector: one its name flags is not read (MG-REQ-0406.1).
fn open_reader<'r, 'k>(
    attached: &'r mut AttachedSource,
    load: &TableLoad<'k>,
    start: Start,
    (current_rows, held): (Option<&RecordBatch>, &BTreeMap<String, String>),
) -> Result<(IncrementalReader<'r>, TablePii<'k>, Detector), LoadError> {
    let pii = TablePii::of(load.source, &load.table.name, load.pii_key)?;
    let mut reader = IncrementalReader::open(attached, load.source, load.table, start)?;
    pii.check(reader.columns(), current_rows)?;
    let existing = current_rows.map(|rows| {
        rows.schema()
            .fields()
            .iter()
            .map(|field| field.name())
            .filter(|raw| !METADATA.contains(&raw.as_str()))
            .map(|raw| held.get(raw).unwrap_or(raw).clone())
            .collect::<BTreeSet<String>>()
    });
    let detector = Detector::new(
        (&load.source.name, &load.table.name),
        reader.columns().iter().map(|column| column.name.clone()),
        existing.as_ref(),
        pii.decisions(),
    )
    .requiring(required(load.table, &reader.options().deletes));
    if let Some(error) = detector.required_flagged() {
        return Err(error.into());
    }
    let skipped = [pii.blocked(), detector.named()].concat();
    reader.project(&skipped, &pii.pseudonymized());
    Ok((reader, pii, detector))
}

/// The load to run: a new one, or the unfinished one of `changes` to resume, with the key
/// its read resumes after and the rows it committed (MG-REQ-0418.2).
fn prepare<'a>(
    stores: &Stores<'_>,
    load: &'a TableLoad<'a>,
    changes: &str,
) -> Result<(Step<'a>, Option<Unfinished>), LoadError> {
    let loads = match &load.ops_version {
        Some(version) => registry(stores.ops, version, load)?,
        None => TableLoads::default(),
    };
    let history = read_or_none(stores.raw, changes, load.raw_version.as_ref())?;
    let resume = match (&history, load.table.key.is_empty()) {
        (Some(history), false) => unfinished(history, &loads.recorded, &load.table.key)
            .map_err(|error| rows_error(load, error))?,
        _ => None,
    };
    let (load_id, extracted_at) = match &resume {
        Some(resume) => (resume.load_id.clone(), resume.extracted_at),
        None => (
            crate::new_load_id(stores.clock, stores.random),
            stores.clock.now(),
        ),
    };
    let held = recorded_names(
        stores.ops,
        load.ops_version.as_ref(),
        [load.source.name.as_str(), &load.table.name],
        &loads.ok,
    )?;
    let step = Step {
        load,
        load_id,
        extracted_at,
        before: loads
            .last
            .as_ref()
            .and_then(|last| last.watermark_after.clone()),
        checked: loads.deletes_checked_at,
        resumed: resume.is_some(),
        held,
        named: Named::default(),
    };
    Ok((step, resume))
}

/// The loads of the table recorded at `version` of the ops store; none when `ops.loads` does
/// not exist yet.
fn registry(
    ops: &dyn StorageAdapter,
    version: &VersionRef,
    load: &TableLoad<'_>,
) -> Result<TableLoads, RawError> {
    match table_loads(ops, version, &load.source.name, &load.table.name) {
        Err(RawError::Registry(mergus_adapter::AdapterError::VersionUnavailable { .. })) => {
            Ok(TableLoads::default())
        }
        other => other,
    }
}

/// The schema of the source's columns: that of the rows read, else that of the current
/// table without its metadata columns.
pub(crate) fn source_schema(
    rows: &[RecordBatch],
    deleted: &[RecordBatch],
    current: Option<&RecordBatch>,
) -> Option<SchemaRef> {
    if let Some(batch) = rows.iter().chain(deleted).next() {
        return Some(batch.schema());
    }
    let current = current?;
    let fields = current
        .schema()
        .fields()
        .iter()
        .filter(|field| !METADATA.contains(&field.name().as_str()))
        .cloned()
        .collect::<Vec<_>>();
    Some(Arc::new(Schema::new(fields)))
}

/// Appends `rows` to `table` through `raw` and commits.
pub(crate) fn append(
    raw: &mut dyn StorageAdapter,
    table: &str,
    rows: RecordBatch,
) -> Result<VersionRef, RawError> {
    let schema = rows.schema();
    raw.write(
        table,
        WriteMode::Append,
        Box::new(RecordBatchIterator::new([Ok(rows)], schema)),
    )?;
    Ok(raw.commit()?)
}

/// The rows of the load `load_id` in `__changes` at `version`.
pub(crate) fn load_rows(
    raw: &dyn StorageAdapter,
    changes: &str,
    version: Option<&VersionRef>,
    load_id: &str,
) -> Result<Option<RecordBatch>, RawError> {
    let Some(history) = read_or_none(raw, changes, version)? else {
        return Ok(None);
    };
    let rows = rows_of(&history, load_id).map_err(|error| RawError::Rows {
        table: changes.to_owned(),
        error,
    })?;
    Ok(Some(rows))
}

/// An Arrow failure on the rows of `load`.
pub(crate) fn rows_error(load: &TableLoad<'_>, error: ArrowError) -> RawError {
    RawError::Rows {
        table: load.table.name.clone(),
        error,
    }
}

/// The name of the raw table `name`, `raw.<table>`, inside the raw catalog.
fn in_catalog(name: &str) -> String {
    name.strip_prefix(RAW_ALIAS)
        .and_then(|rest| rest.strip_prefix('.'))
        .unwrap_or(name)
        .to_owned()
}

/// The rows of `raw.<source>__<table>__changes` at `raw_version` that readers see: those of
/// the loads recorded `ok` in `ops.loads` at `ops_version`. The rows of an unfinished or a
/// failed load are ignored (MG-REQ-0518.1, MG-REQ-0418.3). `None` when the table has no row yet.
///
/// # Errors
///
/// Returns [`RawError`] when raw or `ops.loads` cannot be read.
pub fn finished_changes(
    raw: &dyn StorageAdapter,
    ops: &dyn StorageAdapter,
    source_name: &str,
    table: &DeclaredTable,
    raw_version: Option<&VersionRef>,
    ops_version: Option<&VersionRef>,
) -> Result<Option<RecordBatch>, RawError> {
    let changes = in_catalog(&table.raw(source_name).changes);
    let Some(history) = read_or_none(raw, &changes, raw_version)? else {
        return Ok(None);
    };
    let recorded = match ops_version {
        Some(version) => match table_loads(ops, version, source_name, &table.name) {
            Err(RawError::Registry(mergus_adapter::AdapterError::VersionUnavailable {
                ..
            })) => TableLoads::default(),
            other => other?,
        },
        None => TableLoads::default(),
    }
    .ok;
    let rows = finished(&history, &recorded).map_err(|error| RawError::Rows {
        table: changes,
        error,
    })?;
    Ok(Some(rows))
}
