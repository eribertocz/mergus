//! An incremental load of one table by chunks: each chunk is a part in the work folder, and one
//! commit adds them all to `__changes`, changes the current rows of their keys and records the
//! load (MG-REQ-0412, MG-REQ-0413, MG-REQ-0415, MG-REQ-0420, MG-REQ-0469).

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU32;
use std::sync::Arc;

use arrow::array::RecordBatch;
use arrow::datatypes::{Schema, SchemaRef};
use arrow::error::ArrowError;
use mergus_adapter::{StorageAdapter, VersionRef};
use mergus_contracts::hash::sha256_hex;
use mergus_ports::{CancelToken, Clock, Random, Timestamp};
use mergus_project::Source;
use mergus_security::{PiiKey, Witness};
use mergus_source::{
    AttachedSource, DeclaredTable, IncrementalReader, LateRows, Renumbered, SourceColumn, Start,
};

use crate::chunk_names::{Named, name_columns};
use crate::chunk_step::{Step, finish, record_failed};
use crate::file_names::recorded_names;
use crate::held::{Detector, HeldColumn, PassedColumn, required};
use crate::load_error::LoadError;
use crate::mask::read_whole;
use crate::parts::{Begun, PartFiles, Parts, what_is_read};
use crate::pii::TablePii;
use crate::raw_reads::columns_at;
use crate::raw_rows::METADATA;
use crate::registry::micros;
use crate::registry_read::{TableLoads, loads_of};
use crate::room::{check_room, estimated, room_of};
use crate::{RawError, chunk_bound};

/// The stores and ports a load writes through.
pub struct Stores<'a> {
    /// The storage adapter of the store, with raw and the marks of its loads.
    pub store: &'a mut dyn StorageAdapter,
    /// The wall clock: `_extracted_at` and the duration of the load.
    pub clock: &'a dyn Clock,
    /// The bits of a new load id.
    pub random: &'a dyn Random,
    /// The run's cancel token, checked before each chunk after the first; `None` never
    /// cancels.
    pub cancel: Option<&'a CancelToken>,
    /// The witness of the secret values the process read, which checks every mark written
    /// (MG-REQ-0145); `None` checks nothing.
    pub witness: Option<&'a Witness>,
    /// Where what is read is kept until it is in the store (MG-REQ-0469.1).
    pub parts: PartFiles<'a>,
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
    /// The latest version of the store; `None` before its first commit.
    pub version: Option<VersionRef>,
    /// The key of pseudonyms, resolved once for the run; `None` when no decision
    /// pseudonymizes (MG-REQ-1033.1).
    pub pii_key: Option<&'a PiiKey>,
}

/// What a load did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadOutcome {
    /// The load id, that of the unfinished load it went on from if any (MG-REQ-0469.2).
    pub load_id: String,
    /// Whether it went on from the parts of an unfinished load.
    pub resumed: bool,
    /// The version of the store after the load.
    pub version: VersionRef,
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

/// Loads `load.table` from `attached` into raw by chunks, and records it in `mergus.loads`.
///
/// - The read starts at `watermark − overlap` of the last recorded load (MG-REQ-0412). Each
///   chunk appends to `__changes` the rows that differ from the current row of their key
///   (MG-REQ-0412.3) and the rows the delete column marks deleted (MG-REQ-0415.2), with the
///   load's `_load_id` and `_extracted_at`. Until the load ends they are a part of it in
///   `stores.parts`, and the read moves past a chunk only once its part is written
///   (MG-REQ-0469.2).
/// - One commit appends the parts, then the deletes a due `compare` found (MG-REQ-0415.3), and
///   rewrites the current table from the load's rows, with its row of `mergus.loads`
///   (MG-REQ-0469, MG-REQ-0413, MG-REQ-0542.1).
/// - Its `watermark_after` is the load's bound: the largest incremental value the source held
///   before the first chunk, written before the first part of the load, so that a
///   change made while the load reads, or is interrupted, is above it and the next load reads
///   it (MG-REQ-0465).
/// - A load that was interrupted goes on with the same id after its last part, when the table
///   has a `key`; without one, or once what the table reads, its source's columns or its last
///   load changed, the table is read again whole (MG-REQ-0469.2 to MG-REQ-0469.4).
/// - Before it reads, the disk must have the room of its estimate, or the load fails with
///   `MG-0429` (MG-REQ-0469.5).
///
/// - The `[pii]` decisions of the table apply from the first load (MG-REQ-1031): a blocked
///   column is not read, a pseudonymized one is read as DuckDB's `VARCHAR` and its values
///   replaced by their pseudonyms with `load.pii_key` (MG-REQ-1033) before raw is written.
///   With the key of a `dev-*` environment its `allow` columns are masked too, and a table
///   that compares one of them with its source is read whole (MG-REQ-1205).
///   A decided column the source lacks stops the table: `MG-1005`, or `MG-0405` for a
///   column of the last load.
/// - A column raw does not have, with no decision, passes through the PII detector
///   (MG-REQ-0406, MG-REQ-1031.2): one its name flags is not read; otherwise the first 100
///   non-null values the load reads are its sample, taken before the first chunk is written,
///   and one its sample flags is removed from every chunk. Each column held is an `MG-1008`
///   warning of the outcome; each that passes a report line, but at the table's first load.
///
/// A load that fails is recorded as `failed` with its code, in a commit of its own, and changes
/// nothing else in the store; the row of the load takes its place when a later one goes on from
/// its parts and ends well. A repeated key, `MG-0504`, makes the next load begin again
/// (MG-REQ-0518.3).
///
/// # Errors
///
/// - [`LoadError::Source`] when the source cannot be read, `MG-0411` and `MG-0413` among them;
/// - [`LoadError::Raw`] when raw or `mergus.loads` cannot be read or written;
/// - [`LoadError::Parts`] and [`LoadError::NoRoom`] when what is read cannot be kept.
pub fn load_table(
    stores: &mut Stores<'_>,
    attached: &mut AttachedSource,
    load: &TableLoad<'_>,
) -> Result<LoadOutcome, LoadError> {
    let whole = read_whole(load.source, load.table, load.pii_key);
    let load = &TableLoad {
        table: whole.as_ref().unwrap_or(load.table),
        ..load.clone()
    };
    let mut step = prepare(stores, stores.parts, load)?;
    match read_table(stores, attached, &mut step, whole.is_some()) {
        Ok(Some(outcome)) => Ok(outcome),
        // The parts are of other columns than those the source has now (MG-REQ-0469.4).
        Ok(None) => load_table(stores, attached, load),
        Err(error) => Err(record_failed(stores, &step, error)),
    }
}

/// Reads and writes the load of `step`, `whole` when it compares nothing with its source; `None`,
/// its parts deleted, when it goes on from parts of other columns.
fn read_table(
    stores: &mut Stores<'_>,
    attached: &mut AttachedSource,
    step: &mut Step<'_>,
    whole: bool,
) -> Result<Option<LoadOutcome>, LoadError> {
    let load = step.load;
    let names = load.table.raw();
    let (changes, current) = (names.changes, names.current);
    // Its columns only: the rows are read by the keys of each chunk (MG-REQ-0460).
    let columns = columns_at(stores.store, &current, load.version.as_ref())?;
    let start = Start {
        chunk_rows: load.chunk_rows,
        watermark: step.before.clone(),
        resume_after: step.parts.borrow().last(),
        whole,
    };
    let held = step.held.clone();
    let of_raw = (columns.as_ref(), &held);
    let (mut reader, mut pii, mut detector) = open_reader(attached, step, start, of_raw)?;
    if !begun(stores, &reader, step, &mut detector)? {
        return Ok(None);
    }
    let skipped = [pii.blocked(), detector.named()].concat();
    step.named = name_columns(&mut reader, &load.table.name, of_raw, &skipped);
    pii.rename(step.named.renamed.clone());
    let progress = crate::chunk_read::read_chunks(
        stores,
        (&mut reader, &pii, &mut detector),
        step,
        (columns.as_ref(), &current),
    )?;
    let outcome = finish(stores, &mut reader, step, progress, (&changes, &current))?;
    Ok(Some(reported(outcome, detector)))
}

/// Writes what the load of `step` is before its first part (MG-REQ-0465.1), or gives `detector`
/// what the parts it goes on from decided. Returns `false`, its parts deleted, when they are of
/// other columns than those `reader` found.
fn begun(
    stores: &Stores<'_>,
    reader: &IncrementalReader<'_>,
    step: &Step<'_>,
    detector: &mut Detector,
) -> Result<bool, LoadError> {
    let load = step.load;
    let mut parts = step.parts.borrow_mut();
    let columns = columns_hash(reader.columns());
    if let Some(begun) = parts.begun() {
        if begun.columns == columns {
            detector.resume(&begun.decided);
            return Ok(true);
        }
        parts.clear().map_err(LoadError::Parts)?;
        return Ok(false);
    }
    check_room(
        stores.parts,
        (&load.source.name, &load.table.name),
        step.room,
    )?;
    let begun = Begun {
        load_id: step.load_id.clone(),
        extracted_at: micros(step.extracted_at),
        what: step.what.clone(),
        columns,
        after: step.after.clone(),
        bound: step.bound.clone(),
        ..Begun::default()
    };
    parts.begin(begun).map_err(LoadError::Parts)?;
    Ok(true)
}

/// The hash of `columns`, in their order.
fn columns_hash(columns: &[SourceColumn]) -> String {
    let mut text = String::new();
    for column in columns {
        text.push_str(&format!("{:?} {:?}\n", column.name, column.data_type));
    }
    sha256_hex(text.as_bytes())
}

/// `outcome` with what `detector` reports (MG-REQ-0406.2, MG-REQ-0406.3).
fn reported(mut outcome: LoadOutcome, detector: Detector) -> LoadOutcome {
    let detected = detector.report();
    outcome.held = detected.held;
    outcome.passed = detected.passed;
    outcome
}

/// The read of a table, with its `[pii]` decisions and its detector.
type Opened<'r, 'k> = (IncrementalReader<'r>, TablePii<'k>, Detector);

/// Opens the read of the load of `step` at `start`, with the `[pii]` decisions of its table
/// applied: the decisions are read, and the key checked, before the source is; a decided column
/// must be in the source (MG-REQ-1031, MG-REQ-1033.1). The columns raw does not have pass through
/// the PII detector: one its name flags is not read (MG-REQ-0406.1). A load that begins also asks
/// for its bound (MG-REQ-0465.1) and for the room it needs (MG-REQ-0469.5).
fn open_reader<'r, 'k>(
    attached: &'r mut AttachedSource,
    step: &mut Step<'k>,
    start: Start,
    (current_rows, held): (Option<&RecordBatch>, &BTreeMap<String, String>),
) -> Result<Opened<'r, 'k>, LoadError> {
    let load = step.load;
    let mut pii = TablePii::of(load.source, &load.table.name, load.pii_key)?;
    // Asked before the first chunk; its failure is told after those of the table itself,
    // which say more.
    let begins = step.parts.borrow().begun().is_none();
    let asked = match begins {
        true => chunk_bound::largest(attached, load.table),
        false => Ok(step.bound.clone()),
    };
    let rows = match (begins, &step.before) {
        (false, _) => Some(0),
        (true, Some(_)) => step.last_rows,
        (true, None) => estimated(attached, load.table),
    };
    let mut reader = IncrementalReader::open(attached, load.source, load.table, start)?;
    pii.check(reader.columns(), current_rows)?;
    pii.mask(reader.columns());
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
    reader.project(&skipped, &pii.as_text());
    step.bound = asked?;
    step.room = room_of(rows.unwrap_or_default(), reader.columns());
    Ok((reader, pii, detector))
}

/// The load to run: a new one, or the unfinished one whose parts the work folder holds, when it
/// is one of the same reads and no load of the table ended since (MG-REQ-0469.2, MG-REQ-0469.4).
/// A table without `key` begins again (MG-REQ-0469.3).
fn prepare<'a>(
    stores: &Stores<'_>,
    kept: PartFiles<'a>,
    load: &'a TableLoad<'a>,
) -> Result<Step<'a>, LoadError> {
    let (source, table) = (load.source.name.as_str(), load.table.name.as_str());
    let loads = match &load.version {
        Some(version) => loads_of(stores.store, version, source, load.table)?,
        None => TableLoads::default(),
    };
    let after = loads.ok_order.last().map(|(_, load_id)| load_id.clone());
    let what = what_is_read(load.source, table, load.pii_key);
    let mut parts = Parts::open(kept, source, table);
    if load.table.key.is_empty() {
        parts.clear().map_err(LoadError::Parts)?;
    }
    let resumed = parts.resumed(&what, after.as_deref());
    let resumed = resumed.map_err(LoadError::Parts)?.cloned();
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
    let version = load.version.as_ref();
    let held = recorded_names(stores.store, version, [source, table], &loads.ok)?;
    let last = loads.last.as_ref();
    Ok(Step {
        load,
        bound: resumed.as_ref().and_then(|begun| begun.bound.clone()),
        known: loads.recorded.contains(&load_id),
        load_id,
        extracted_at,
        before: last.and_then(|last| last.watermark_after.clone()),
        checked: loads.deletes_checked_at,
        last_rows: last.and_then(|last| u64::try_from(last.rows).ok()),
        room: 0,
        what,
        after,
        resumed: resumed.is_some(),
        parts: RefCell::new(parts),
        held,
        named: Named::default(),
    })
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

/// An Arrow failure on the rows of `load`.
pub(crate) fn rows_error(load: &TableLoad<'_>, error: ArrowError) -> RawError {
    RawError::Rows {
        table: load.table.name.clone(),
        error,
    }
}
