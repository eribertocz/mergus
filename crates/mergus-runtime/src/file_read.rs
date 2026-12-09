//! Reading the files of a load, one commit each (MG-REQ-0453.4, MG-REQ-0453.5), and its last
//! commit and registry rows (MG-REQ-0457, MG-REQ-0458).

use std::collections::BTreeMap;

use arrow::array::{BooleanArray, RecordBatch, RecordBatchIterator};
use arrow::compute::filter_record_batch;
use arrow::datatypes::SchemaRef;
use mergus_adapter::{StorageAdapter, VersionRef, WriteMode};
use mergus_ports::{DatabaseConnection, FileSystem};
use mergus_source::{FileOptions, RawNames, Vanished, read_file};

use crate::chunk_rows::read_or_none;
use crate::file_current::{Leaving, final_rows, texts};
use crate::file_error::FileLoadError;
use crate::file_load::{FileLoad, FileOutcome, FilePorts, rows_error};
use crate::file_pii::FilePii;
use crate::file_plan::{Action, Plan, sha256};
use crate::file_prepare::{Prepared, raw_types};
use crate::file_registry::{FileRecord, FileStatus};
use crate::file_resume::{begin, kept_dialect, prepare_all};
use crate::file_rows::{FILE_COLUMNS, RawTypes, file_rows, widened};
use crate::file_sample::sampled;
use crate::file_step::FileStep;
use crate::held::Detected;
use crate::raw_rows::METADATA;
use crate::unclassified::check_classified;
use crate::{RawError, Stores};

/// What a file load reads and writes, and how far it went.
pub(crate) struct Ctx<'a> {
    /// The table's options.
    pub(crate) options: &'a FileOptions,
    /// The load.
    pub(crate) load: &'a FileLoad<'a>,
    /// Its identity.
    pub(crate) step: &'a FileStep,
    /// The `[pii]` decisions of its table (MG-REQ-1031).
    pub(crate) pii: &'a FilePii<'a>,
    /// `__changes` inside the raw catalog.
    pub(crate) changes: String,
    /// The current table inside the raw catalog.
    pub(crate) current: String,
    /// The latest version of raw.
    pub(crate) raw_version: Option<VersionRef>,
    /// Whether the load committed a file.
    pub(crate) committed: bool,
    /// The raw columns of the table and the names the load gives (MG-REQ-0455).
    pub(crate) names: RawNames,
}

/// The files a load read.
#[derive(Default)]
pub(crate) struct Read {
    /// The rows of `ops.load_files` of the files read, by path.
    pub(crate) records: BTreeMap<String, FileRecord>,
    /// The rows read.
    pub(crate) rows: i64,
    /// The schema of the raw tables; `None` when the table has no column yet.
    pub(crate) schema: Option<SchemaRef>,
    /// The rows of `__changes` to rewrite with new columns, until a commit does.
    pub(crate) widen: Option<RecordBatch>,
    /// Each file that lacks raw columns, with them.
    pub(crate) missing: Vec<(String, Vec<String>)>,
    /// What the PII detector reported (MG-REQ-0406).
    pub(crate) detected: Detected,
}

/// Reads the files of `plan` to read, in the order of their paths, and commits each one's
/// rows to `__changes`. A file an unfinished load committed is not read again when it was
/// not modified since that load started; otherwise its committed rows are dropped and it is
/// read again (MG-REQ-0453.4).
pub(crate) fn read_files(
    stores: &mut Stores<'_>,
    ports: FilePorts<'_>,
    ctx: &mut Ctx<'_>,
    plan: &Plan,
    history: Option<&RecordBatch>,
    held: Option<RawTypes>,
) -> Result<Read, FileLoadError> {
    let mut connection = ports.database.connect_files(ctx.load.directory)?;
    let connection = connection.as_mut();
    let (files, kept) = prepare_all((connection, ports.fs), ctx, plan)?;
    if files.is_empty() && history.is_none() {
        return Ok(Read::default());
    }
    let types = raw_types(ctx.options, &files, held.as_ref())?;
    let sampled = sampled(stores, (connection, ports.fs), ctx, &files, types)?;
    let (types, source, mut ahead) = (sampled.types, sampled.source, sampled.ahead);
    let mut read = begin(ctx, &files, history, held.as_ref(), (&types, &source))?;
    read.detected = sampled.detected;
    for (index, file) in files.iter().enumerate() {
        if stores.cancel.is_some_and(crate::CancelToken::is_cancelled) {
            return Err(FileLoadError::Cancelled);
        }
        let path = file.planned.file.path.clone();
        let rows = match ahead.remove(&index) {
            Some(rows) => rows,
            None => read_one(connection, ports.fs, ctx, file, (&types, &source))?,
        };
        let rows = commit_file(stores, ctx, &mut read, rows)?;
        let lacks = file.lacks(&types);
        if !lacks.is_empty() {
            read.missing.push((path.clone(), lacks));
        }
        let dialect = file.dialect.as_ref().map(mergus_source::Dialect::to_json);
        read.records
            .insert(path, file.planned.record(rows, dialect));
        read.rows += rows;
    }
    for planned in kept {
        let rows = committed_rows(history, &ctx.step.load_id, &planned.file.path)?;
        let dialect = kept_dialect(connection, ctx, &planned)?;
        read.records
            .insert(planned.file.path.clone(), planned.record(rows, dialect));
        read.rows += rows;
    }
    Ok(read)
}

/// Reads `file` with the raw `types` and checks that it did not change while it was read
/// (MG-REQ-0453.5), and returns its rows in raw.
pub(crate) fn read_one(
    connection: &mut dyn DatabaseConnection,
    fs: &dyn FileSystem,
    ctx: &Ctx<'_>,
    file: &Prepared,
    (types, source): (&RawTypes, &SchemaRef),
) -> Result<RecordBatch, FileLoadError> {
    let mut batches = Vec::new();
    if !file.columns.is_empty() {
        let mut keep = |batch: RecordBatch| {
            batches.push(batch);
            Ok(())
        };
        let reads = file.reads(types);
        let fields = file.fields();
        read_file(
            connection,
            file.scan(ctx.options),
            file.dialect.as_ref(),
            (&fields, &reads),
            &mut keep,
        )?;
    }
    let listed = &file.planned.file;
    let entry = fs.entry(&file.path)?;
    let modified = entry.modified.unix_nanos().div_euclid(1_000_000_000);
    let same = entry.size == listed.size
        && modified == i128::from(listed.modified)
        && sha256(fs, &file.path)? == file.planned.hash;
    if !same {
        return Err(FileLoadError::Changed {
            table: ctx.load.table.name.clone(),
            file: listed.path.clone(),
        });
    }
    let batches = batches
        .iter()
        .map(|batch| ctx.pii.batch(batch, &file.pseudonymized))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| rows_error(ctx.load, error))?;
    let metadata = ctx.step.metadata();
    file_rows(&batches, &file.hive, source, &listed.path, &metadata)
        .map_err(|error| rows_error(ctx.load, error).into())
}

/// Appends `rows` to `__changes` in a commit of their own, with the rows to rewrite with new
/// columns first; returns the number of rows.
fn commit_file(
    stores: &mut Stores<'_>,
    ctx: &mut Ctx<'_>,
    read: &mut Read,
    rows: RecordBatch,
) -> Result<i64, FileLoadError> {
    let count = i64::try_from(rows.num_rows()).unwrap_or(i64::MAX);
    if count == 0 {
        return Ok(0);
    }
    // INV-07 asserted before anything of the file is written (MG-REQ-0146).
    let held: Vec<String> = read
        .detected
        .held
        .iter()
        .map(|held| held.column.clone())
        .collect();
    let table = (ctx.load.source.name.as_str(), ctx.load.table.name.as_str());
    check_classified(table, &held, &rows.schema())?;
    stage_widened(stores.raw, ctx, read)?;
    stage(stores.raw, &ctx.changes, WriteMode::Append, rows)?;
    ctx.raw_version = Some(stores.raw.commit().map_err(RawError::Storage)?);
    ctx.committed = true;
    Ok(count)
}

/// Stages `__changes` rewritten with the raw columns added by the load, once.
fn stage_widened(
    raw: &mut dyn StorageAdapter,
    ctx: &Ctx<'_>,
    read: &mut Read,
) -> Result<(), FileLoadError> {
    let (Some(history), Some(schema)) = (read.widen.take(), read.schema.as_ref()) else {
        return Ok(());
    };
    let rows = widened(&[history], schema).map_err(|error| rows_error(ctx.load, error))?;
    stage(raw, &ctx.changes, WriteMode::Replace, rows)
}

/// Stages `rows` for `table` through `raw`.
fn stage(
    raw: &mut dyn StorageAdapter,
    table: &str,
    mode: WriteMode,
    rows: RecordBatch,
) -> Result<(), FileLoadError> {
    let schema = rows.schema();
    raw.write(
        table,
        mode,
        Box::new(RecordBatchIterator::new([Ok(rows)], schema)),
    )
    .map_err(RawError::Storage)?;
    Ok(())
}

/// The rows of `history` that the load `load_id` committed for `path`.
fn committed_rows(
    history: Option<&RecordBatch>,
    load_id: &str,
    path: &str,
) -> Result<i64, FileLoadError> {
    let Some(history) = history else {
        return Ok(0);
    };
    let error = |error| RawError::Rows {
        table: "__changes".to_owned(),
        error,
    };
    let ids = texts(history, METADATA[0]).map_err(error)?;
    let files = texts(history, FILE_COLUMNS[0]).map_err(error)?;
    let count = ids
        .iter()
        .zip(&files)
        .filter(|(id, file)| id.as_deref() == Some(load_id) && file.as_deref() == Some(path))
        .count();
    Ok(i64::try_from(count).unwrap_or(i64::MAX))
}

/// The last commit of the load, which rewrites the current table by file, then its registry
/// rows (MG-REQ-0457, MG-REQ-0458).
pub(crate) fn finish(
    stores: &mut Stores<'_>,
    ctx: &mut Ctx<'_>,
    plan: &Plan,
    mut read: Read,
) -> Result<FileOutcome, FileLoadError> {
    if let Some(schema) = read.schema.clone() {
        rewrite(stores, ctx, plan, &mut read, &schema)?;
    }
    let mut records: Vec<FileRecord> = plan
        .files
        .iter()
        .filter_map(|planned| match planned.action {
            Action::Read => read.records.remove(&planned.file.path),
            Action::Touched | Action::Duplicate(_) => Some(planned.record(0, None)),
        })
        .collect();
    records.extend(plan.vanished.iter().cloned());
    records.sort_by(|left, right| left.path.cmp(&right.path));
    let ops_version = ctx
        .step
        .register(stores, read.rows, &records, ctx.names.given())?;
    Ok(FileOutcome {
        load_id: ctx.step.load_id.clone(),
        resumed: ctx.step.resumed.is_some(),
        mode: ctx.step.mode,
        raw_version: ctx.raw_version.clone(),
        ops_version,
        rows: read.rows,
        files: records,
        duplicates: Vec::new(),
        missing_columns: read.missing,
        no_match: None,
        renumbered: ctx.names.renumbered().to_vec(),
        held: Vec::new(),
        passed: Vec::new(),
    })
}

/// Appends the load's delete rows to `__changes` and replaces the current table, in one
/// commit (MG-REQ-0457, MG-REQ-0518.1).
fn rewrite(
    stores: &mut Stores<'_>,
    ctx: &mut Ctx<'_>,
    plan: &Plan,
    read: &mut Read,
    schema: &SchemaRef,
) -> Result<(), FileLoadError> {
    let load = ctx.load;
    let error = |error| rows_error(load, error);
    let step = ctx.step;
    let history = read_or_none(stores.raw, &ctx.changes, ctx.raw_version.as_ref())?;
    let loaded = match history {
        Some(history) => widened(&[history], schema).map_err(error)?,
        None => RecordBatch::new_empty(schema.clone()),
    };
    let loaded = own_rows(&loaded, &step.load_id, true).map_err(error)?;
    let prior = read_or_none(stores.raw, &ctx.current, load.raw_version.as_ref())?
        .map(|prior| own_rows(&prior, &step.load_id, false))
        .transpose()
        .map_err(error)?;
    let leaving = leaving(plan, ctx.options.vanished);
    let rows = final_rows(
        prior.as_ref(),
        &loaded,
        &leaving,
        &load.table.key,
        &step.metadata(),
    )
    .map_err(error)?
    .map_err(|repeated| RawError::RepeatedKey {
        source_name: load.source.name.clone(),
        table: load.table.name.clone(),
        key: repeated.key,
    })?;
    stage_widened(stores.raw, ctx, read)?;
    if rows.deletes.num_rows() > 0 {
        stage(stores.raw, &ctx.changes, WriteMode::Append, rows.deletes)?;
    }
    stage(stores.raw, &ctx.current, WriteMode::Replace, rows.current)?;
    ctx.raw_version = Some(stores.raw.commit().map_err(RawError::Storage)?);
    Ok(())
}

/// With `mine`, the rows of `rows` of the load `load_id` that are not deletes; without, the
/// rows of other loads.
fn own_rows(
    rows: &RecordBatch,
    load_id: &str,
    mine: bool,
) -> Result<RecordBatch, arrow::error::ArrowError> {
    let ids = texts(rows, METADATA[0])?;
    let deleted = texts(rows, METADATA[2])?;
    let mask: BooleanArray = ids
        .iter()
        .zip(&deleted)
        .map(|(id, deleted)| {
            let own = id.as_deref() == Some(load_id);
            Some(if mine {
                own && deleted.as_deref() != Some("true")
            } else {
                !own
            })
        })
        .collect();
    filter_record_batch(rows, &mask)
}

/// The files of `plan` whose earlier rows leave the current table.
fn leaving(plan: &Plan, vanished: Vanished) -> Leaving {
    let gone: Vec<&str> = plan
        .vanished
        .iter()
        .filter(|record| record.status == FileStatus::Vanished)
        .map(|record| record.path.as_str())
        .collect();
    let mut leaving = Leaving::default();
    for path in &plan.leaving {
        if vanished == Vanished::Delete && gone.contains(&path.as_str()) {
            leaving.vanished.insert(path.clone());
        } else {
            leaving.changed.insert(path.clone());
        }
    }
    leaving
}
