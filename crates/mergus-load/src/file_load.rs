//! A load of one file table: each file read is one commit to `__changes`, the last commit
//! changes the current table by file, and only then are the load's `ops.loads` row and its
//! `ops.load_files` rows written (MG-REQ-0453 to MG-REQ-0459).

use mergus_contracts::Text;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use arrow::array::RecordBatch;
use mergus_adapter::{StorageAdapter, VersionRef};
use mergus_ports::{Database, FileSystem};
use mergus_project::Source;
use mergus_security::PiiKey;
use mergus_source::{
    DeclaredTable, FileFormat, FileOptions, FileTable, RawColumn, RawNames, Renumbered,
    SOURCE_SHEET, file_options, list_files,
};

use crate::file_error::FileLoadError;
use crate::file_names::recorded_names;
use crate::file_pii::FilePii;
use crate::file_plan::{Action, plan};
use crate::file_read::{Ctx, finish, read_files};
use crate::file_registry::{FileRecord, PathState, recorded_files};
use crate::file_rows::{FILE_COLUMNS, RawTypes, held_types};
use crate::file_step::{FileStep, fail, unfinished};
use crate::held::{HeldColumn, PassedColumn};
use crate::mask::read_whole;
use crate::raw_reads::{after_load, columns_at, rows_at};
use crate::raw_rows::METADATA;
use crate::registry_read::{TableLoads, table_loads};
use crate::{LoadMode, RAW_ALIAS, RawError, Stores};

/// One file table to load.
#[derive(Clone, Debug)]
pub struct FileLoad<'a> {
    /// The source, as `mergus-project` validated it.
    pub source: &'a Source,
    /// The declared table.
    pub table: &'a DeclaredTable,
    /// The `location` of the source, as written, for errors.
    pub location: &'a str,
    /// The directory `location` names, resolved against the project root.
    pub directory: &'a Path,
    /// The raw columns the project uses; `None` reads every column. Only Parquet files are
    /// read with fewer columns, the key always among them (MG-REQ-0454.3, MG-REQ-0404).
    pub projection: Option<&'a [String]>,
    /// The latest version of raw; `None` before its first commit.
    pub raw_version: Option<VersionRef>,
    /// The latest version of the ops store; `None` before its first commit.
    pub ops_version: Option<VersionRef>,
    /// The key of the pseudonyms, resolved once per run; `None` when the run resolved none
    /// (MG-REQ-1033.1).
    pub pii_key: Option<&'a PiiKey>,
}

/// The ports a file load reads through: the files are listed and hashed through the file
/// system, read only through a connection of the database limited to the location.
#[derive(Clone, Copy)]
pub struct FilePorts<'a> {
    /// The file system.
    pub fs: &'a dyn FileSystem,
    /// The database whose connection reads the files.
    pub database: &'a dyn Database,
}

/// What a file load did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileOutcome {
    /// The load id, that of the unfinished load it resumed if any (MG-REQ-0453.4).
    pub load_id: String,
    /// Whether it resumed an unfinished load.
    pub resumed: bool,
    /// Its `mode`: `full` for the table's first load, `incremental` after (MG-REQ-0453.6).
    pub mode: LoadMode,
    /// The latest version of raw after the load.
    pub raw_version: Option<VersionRef>,
    /// The version of the commit of its registry rows.
    pub ops_version: VersionRef,
    /// The rows read.
    pub rows: i64,
    /// Its rows of `ops.load_files`, in the order of their paths (MG-REQ-0458).
    pub files: Vec<FileRecord>,
    /// Each duplicate, with the path it duplicates, for the report (MG-REQ-0453.3).
    pub duplicates: Vec<(String, String)>,
    /// Each file that lacks raw columns, with them, for the report (MG-REQ-0456.4).
    pub missing_columns: Vec<(String, Vec<String>)>,
    /// `no files match <globs>` when no file matches (MG-REQ-0452.5).
    pub no_match: Option<Text>,
    /// Each name stored under another raw name because it was taken, for the report
    /// (MG-REQ-0455.3).
    pub renumbered: Vec<Renumbered>,
    /// The new columns that look personal, held out of raw: each an `MG-1008` warning
    /// (MG-REQ-0406.2).
    pub held: Vec<HeldColumn>,
    /// The new columns that passed the PII detector, each a report line (MG-REQ-0406.3).
    pub passed: Vec<PassedColumn>,
    /// What the report says of the files read: the rows above a header, those left out, hidden
    /// rows, the cells that made a column `VARCHAR` (MG-REQ-0461 to MG-REQ-0463).
    pub notices: Vec<Text>,
    /// Each file read that has a visible sheet with a table that `sheet` leaves out, with the
    /// sheet (MG-REQ-0462.5).
    pub unread_sheets: Vec<(String, String)>,
}

/// Loads the file table `load.table` into raw and records it in `ops.loads` and
/// `ops.load_files`.
///
/// - A listed file whose path, size and modification time equal its latest recorded row is
///   not opened; any other is hashed, and read only when its content is not loaded: a hash
///   recorded for its path is a touched file, one of another current file a duplicate
///   (MG-REQ-0453.1 to .3).
/// - Each file read is one commit to `__changes`; an interrupted load resumes with the same
///   load id and skips the files it committed (MG-REQ-0453.4). A file that changed while it
///   was read fails the table with `MG-0416` before its rows are committed (MG-REQ-0453.5).
/// - Files are read by DuckDB, strictly, through a connection limited to the location
///   (MG-REQ-0454); types are inferred on the first load and held after (MG-REQ-0456).
/// - The last commit changes the current table by file (MG-REQ-0457): only the rows of the
///   files the load read or that left, or of their keys (MG-REQ-0460.4).
/// - The `[pii]` decisions of the table apply from the first load (MG-REQ-1031): a blocked
///   column is not read and is absent from raw, a pseudonymized one is read as `VARCHAR` and
///   replaced by its pseudonyms with `load.pii_key` (MG-REQ-1033) before raw is written. A
///   decided column a file lacks stops the table with `MG-1005`.
/// - A raw column the load adds, with no decision, passes through the PII detector
///   (MG-REQ-0406.5): one its name flags is not read; one the first 100 non-null values of
///   the files read flag, read ahead before any file is committed, is left out of raw. Each
///   column held is an `MG-1008` warning of the outcome; each that passes a report line, but
///   at the table's first load.
///
/// A load that fails before any commit is recorded as `failed` with its code; one that fails
/// later is left unfinished for the next load to resume, except a repeated key, recorded
/// `failed` with `MG-0504`.
///
/// # Errors
///
/// Returns a [`FileLoadError`] when the table cannot be listed, read or written.
pub fn load_files(
    stores: &mut Stores<'_>,
    ports: FilePorts<'_>,
    load: &FileLoad<'_>,
) -> Result<FileOutcome, FileLoadError> {
    let whole = read_whole(load.source, load.table, load.pii_key);
    let load = &FileLoad {
        table: whole.as_ref().unwrap_or(load.table),
        ..load.clone()
    };
    let options =
        file_options(load.source, &load.table.name).ok_or_else(|| FileLoadError::NotFiles {
            source_name: load.source.name.clone(),
            table: load.table.name.clone(),
        })?;
    let names = load.table.raw(&load.source.name);
    let changes = in_catalog(&names.changes);
    let ops = load.ops_version.as_ref();
    let loads = ops.map_or(Ok(TableLoads::default()), |version| {
        registry(stores.ops, version, load)
    })?;
    let (states, recorded) = recorded(stores, load, &loads)?;
    // Its columns only: the rows are read by load and by file (MG-REQ-0460).
    let version = load.raw_version.as_ref();
    let history = columns_at(stores.raw, &changes, version)?;
    let last = loads.recorded.last().cloned().unwrap_or_default();
    let resume = rows_at(stores.raw, &changes, version, Some(&after_load(&last)))?
        .map_or(Ok(None), |rows| unfinished(rows, &loads.recorded))?;
    let step = FileStep::new(stores, load, mode_after(&loads), (resume, &last));
    let pii = match FilePii::of(load) {
        Ok(pii) => pii.with_existing(history.as_ref().map(raw_columns)),
        Err(error) => return Err(fail(stores, &step, false, error)),
    };
    let mut ctx = Ctx {
        options: &options,
        load,
        step: &step,
        pii: &pii,
        changes,
        current: in_catalog(&names.current),
        raw_version: load.raw_version.clone(),
        committed: false,
        names: RawNames::default(),
    };
    match run(stores, ports, &mut ctx, (&states, &recorded), history) {
        Ok(outcome) => Ok(outcome),
        Err(error) => Err(fail(stores, &step, ctx.committed, error)),
    }
}

/// The mode of the load after `loads`: full until one ended well.
fn mode_after(loads: &TableLoads) -> LoadMode {
    if loads.ok.is_empty() {
        LoadMode::Full
    } else {
        LoadMode::Incremental
    }
}

/// The source columns of raw, by raw name: those of `history` that Mergus does not add.
pub(crate) fn raw_columns(history: &RecordBatch) -> BTreeSet<String> {
    history
        .schema()
        .fields()
        .iter()
        .map(|field| field.name().as_str())
        .filter(|name| !METADATA.contains(name) && !FILE_COLUMNS.contains(name))
        .map(str::to_owned)
        .collect()
}

/// The name each raw column holds, by raw name (MG-REQ-0455.4).
pub(crate) type Held = BTreeMap<String, String>;

/// What `ops` records of the table of `load` in its loads `ok`: the state of each path in
/// `ops.load_files`, and the name each raw column holds in `ops.raw_columns`.
pub(crate) fn recorded(
    stores: &Stores<'_>,
    load: &FileLoad<'_>,
    loads: &TableLoads,
) -> Result<(BTreeMap<String, PathState>, Held), RawError> {
    let table = [load.source.name.as_str(), &load.table.name];
    let version = load.ops_version.as_ref();
    let states = recorded_files(&*stores.ops, version, table, &loads.ok_order)?;
    let names = recorded_names(&*stores.ops, version, table, &loads.ok)?;
    Ok((states, names))
}

/// Lists, plans, reads and finishes the load of `ctx`.
fn run(
    stores: &mut Stores<'_>,
    ports: FilePorts<'_>,
    ctx: &mut Ctx<'_>,
    (states, recorded): (&BTreeMap<String, PathState>, &BTreeMap<String, String>),
    history: Option<RecordBatch>,
) -> Result<FileOutcome, FileLoadError> {
    let load = ctx.load;
    let table = FileTable {
        source_name: &load.source.name,
        table: &load.table.name,
        location: load.location,
        directory: load.directory,
    };
    let listing = list_files(ports.fs, table, &ctx.options.globs)?;
    let plan = plan(
        ports.fs,
        load.directory,
        &listing.files,
        states,
        ctx.options.vanished,
    )?;
    let held = history
        .as_ref()
        .map(held_types)
        .transpose()
        .map_err(|error| rows_error(load, error))?;
    ctx.names = raw_names(ctx.options, held.as_ref(), recorded);
    ctx.names.check_rename(&ctx.options.rename)?;
    let mut read = read_files(stores, ports, ctx, &plan, history.as_ref(), held)?;
    let detected = std::mem::take(&mut read.detected);
    let mut outcome = finish(stores, ctx, &plan, read)?;
    outcome.held = detected.held;
    outcome.passed = detected.passed;
    outcome.no_match = listing.report();
    outcome.duplicates = plan
        .files
        .iter()
        .filter_map(|planned| match &planned.action {
            Action::Duplicate(of) => Some((planned.file.path.clone(), of.clone())),
            Action::Read | Action::Touched => None,
        })
        .collect();
    Ok(outcome)
}

/// The raw columns `held` of the table, each with the name `recorded` in `ops.raw_columns`,
/// else its own name, and the columns Mergus adds (MG-REQ-0455.3, MG-REQ-0455.4).
pub(crate) fn raw_names(
    options: &FileOptions,
    held: Option<&RawTypes>,
    recorded: &BTreeMap<String, String>,
) -> RawNames {
    let excel = options.format == FileFormat::Excel;
    let existing = held
        .into_iter()
        .flatten()
        .filter(|(raw, _)| !excel || raw != SOURCE_SHEET)
        .map(|(raw, _)| RawColumn {
            name: recorded.get(raw).cloned().unwrap_or_else(|| raw.clone()),
            raw: raw.clone(),
        })
        .collect();
    let mut reserved: Vec<&str> = METADATA.iter().chain(&FILE_COLUMNS).copied().collect();
    if excel {
        reserved.push(SOURCE_SHEET);
    }
    RawNames::new(existing, &reserved)
}

/// The loads of the table recorded at `version` of the ops store; none when `ops.loads` does
/// not exist yet.
pub(crate) fn registry(
    ops: &dyn StorageAdapter,
    version: &VersionRef,
    load: &FileLoad<'_>,
) -> Result<TableLoads, RawError> {
    match table_loads(ops, version, &load.source.name, &load.table.name) {
        Err(RawError::Registry(mergus_adapter::AdapterError::VersionUnavailable { .. })) => {
            Ok(TableLoads::default())
        }
        other => other,
    }
}

/// An Arrow failure on the rows of `load`.
pub(crate) fn rows_error(load: &FileLoad<'_>, error: arrow::error::ArrowError) -> RawError {
    RawError::Rows {
        table: load.table.name.clone(),
        error,
    }
}

/// The name of the raw table `name`, `raw.<table>`, inside the raw catalog.
pub(crate) fn in_catalog(name: &str) -> String {
    name.strip_prefix(RAW_ALIAS)
        .and_then(|rest| rest.strip_prefix('.'))
        .unwrap_or(name)
        .to_owned()
}
