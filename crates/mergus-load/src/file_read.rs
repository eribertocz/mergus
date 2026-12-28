//! Reading the files of a load, one commit each (MG-REQ-0453.4, MG-REQ-0453.5), and its last
//! commit and registry rows (MG-REQ-0457, MG-REQ-0458).

use mergus_contracts::Text;
use std::collections::{BTreeMap, BTreeSet};

use arrow::array::{BooleanArray, RecordBatch};
use arrow::compute::filter_record_batch;
use arrow::datatypes::SchemaRef;
use mergus_adapter::{RowFilter, VersionRef};
use mergus_ports::{DatabaseConnection, FileSystem};
use mergus_source::{FileOptions, RawNames, Vanished, read_file};

use crate::chunk_finish::live_rows;
use crate::chunk_rows::load_ids;
use crate::file_current::{Leaving, final_rows, texts};
use crate::file_error::FileLoadError;
use crate::file_load::{FileLoad, FileOutcome, FilePorts, rows_error};
use crate::file_notices::{notices, unread_sheets};
use crate::file_pii::FilePii;
use crate::file_plan::{Action, Plan, Planned, sha256};
use crate::file_prepare::Prepared;
use crate::file_registry::{FileRecord, FileStatus};
use crate::file_resume::{begin, kept_dialect, prepare_all};
use crate::file_rows::{FILE_COLUMNS, RawTypes, file_rows, widened};
use crate::file_sample::sampled;
use crate::file_step::FileStep;
use crate::file_types::raw_types;
use crate::file_write::{commit_file, replace, stage_changes};
use crate::held::Detected;
use crate::raw_reads::{columns_at, of_load, read as read_back, rows_at};
use crate::raw_rows::holds;
use crate::{RawError, Stores, file_excel, file_forms};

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

impl Ctx<'_> {
    /// How many rows of `file` the unfinished load it resumes committed.
    fn committed_rows(&self, file: &str) -> i64 {
        let committed = self.step.resumed.as_ref();
        let rows = committed.and_then(|files| files.get(file));
        rows.copied().unwrap_or_default()
    }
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
    /// The files read again whose earlier rows of this load leave `__changes` with its next
    /// commit (MG-REQ-0453.4).
    pub(crate) again: BTreeSet<String>,
    /// Whether the load adds a raw column `__changes` does not have yet: the first rows it
    /// writes add it (MG-REQ-0285.1).
    pub(crate) widens: bool,
    /// Each file that lacks raw columns, with them.
    pub(crate) missing: Vec<(String, Vec<String>)>,
    /// What the PII detector reported (MG-REQ-0406).
    pub(crate) detected: Detected,
    /// What the report says of the files.
    pub(crate) notices: Vec<Text>,
    /// Each file with a sheet that the table leaves out (MG-REQ-0462.5).
    pub(crate) unread: Vec<(String, String)>,
}

impl Read {
    /// Adds the `rows` read of the file `planned`, read with `dialect`.
    fn add(&mut self, planned: &Planned, rows: i64, dialect: Option<String>) {
        self.records
            .insert(planned.file.path.clone(), planned.record(rows, dialect));
        self.rows += rows;
    }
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
    let mut read = begin(ctx, &files, held.as_ref(), (&types, &source));
    read.notices = notices(ctx.options, &files, held.as_ref(), &types);
    read.unread = unread_sheets(&files);
    read.detected = sampled.detected;
    for (index, file) in files.iter().enumerate() {
        if stores
            .cancel
            .is_some_and(mergus_ports::CancelToken::is_cancelled)
        {
            return Err(FileLoadError::Cancelled);
        }
        let rows = match ahead.remove(&index) {
            Some(rows) => rows,
            None => read_one(connection, ports.fs, ctx, file, (&types, &source))?,
        };
        let rows = commit_file(stores, ctx, &mut read, rows)?;
        let lacks = file.lacks(&types);
        if !lacks.is_empty() {
            read.missing.push((file.planned.file.path.clone(), lacks));
        }
        let dialect = file.dialect.as_ref().map(mergus_source::Dialect::to_json);
        read.add(&file.planned, rows, dialect);
    }
    for planned in kept {
        let rows = ctx.committed_rows(&planned.file.path);
        let dialect = kept_dialect(connection, ctx, &planned)?;
        read.add(&planned, rows, dialect);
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
    let batches = file_batches((connection, fs), ctx, file, (types, source))?;
    let listed = &file.planned.file;
    if !unchanged(fs, file)? {
        return Err(FileLoadError::Changed {
            table: ctx.load.table.name.clone(),
            file: listed.path.clone(),
        });
    }
    let batches = batches
        .iter()
        .map(|batch| {
            let batch = ctx.pii.batch(batch, &file.pseudonymized)?;
            ctx.pii.masked(&batch, file.masked.iter(), types)
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| rows_error(ctx.load, error))?;
    let metadata = ctx.step.metadata();
    let hive = file.hive.iter().map(|(raw, _)| raw);
    file_rows(&batches, &file.hive, source, &listed.path, &metadata)
        .and_then(|rows| {
            let hive = hive.filter(|raw| file.masked.contains(*raw));
            ctx.pii.masked(&rows, hive, types)
        })
        .map_err(|error| rows_error(ctx.load, error).into())
}

/// The rows of `file` as it gives them, its columns in the types of `source`.
fn file_batches(
    (connection, fs): (&mut dyn DatabaseConnection, &dyn FileSystem),
    ctx: &Ctx<'_>,
    file: &Prepared,
    (types, source): (&RawTypes, &SchemaRef),
) -> Result<Vec<RecordBatch>, FileLoadError> {
    let how = (ctx.options, ctx.pii);
    let mut batches = Vec::new();
    if file.columns.is_empty() {
        return Ok(batches);
    }
    if file.workbook.is_some() {
        return file_excel::rows(fs, how, file, source);
    }
    let mut keep = |batch: RecordBatch| {
        batches.push(batch);
        Ok(())
    };
    let (reads, fields) = (file.reads(types), file.fields());
    read_file(
        connection,
        file.scan(ctx.options),
        file.dialect.as_ref(),
        (&fields, &reads),
        &mut keep,
    )?;
    file_forms::typed(how, file, batches, source)
}

/// Whether `file` is still the one that was listed and hashed.
fn unchanged(fs: &dyn FileSystem, file: &Prepared) -> Result<bool, FileLoadError> {
    let listed = &file.planned.file;
    let entry = fs.entry(&file.path)?;
    let modified = entry.modified.unix_nanos().div_euclid(1_000_000_000);
    Ok(entry.size == listed.size
        && modified == i128::from(listed.modified)
        && sha256(fs, &file.path)? == file.planned.hash)
}

/// The last commit of the load, which changes the current table by file, then its registry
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
        notices: read.notices,
        unread_sheets: read.unread,
    })
}

/// Appends the load's delete rows to `__changes` and changes the rows of the current table of
/// the files, or of the keys, the load touched, in one commit (MG-REQ-0457, MG-REQ-0518.1,
/// MG-REQ-0460.4).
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
    let leaving = leaving(plan, ctx.options.vanished);
    if leaving.is_empty() && is_unchanged(stores, ctx, read, schema)? {
        return Ok(());
    }
    let loaded = loaded(stores, ctx, &read.again, schema)?;
    let gone = gone(stores, ctx, &leaving, schema)?;
    let key = &load.table.key;
    let rows = final_rows(&gone, &loaded, &leaving, key, &step.metadata())
        .map_err(error)?
        .map_err(|repeated| RawError::RepeatedKey {
            source_name: load.source.name.clone(),
            table: load.table.name.clone(),
            key: repeated.key,
        })?;
    if rows.deletes.num_rows() != 0 || read.widens || !read.again.is_empty() {
        stage_changes(stores.raw, ctx, read, rows.deletes)?;
    }
    let current = (ctx.current.as_str(), &*ctx);
    replace(stores.raw, current, &rows.key, rows.replaced, rows.current)?;
    ctx.raw_version = Some(stores.raw.commit().map_err(RawError::Storage)?);
    Ok(())
}

/// Whether the load changes nothing in raw: it committed no file, resumes no load, and the
/// current table already holds each column of `schema`. It then makes no commit of raw
/// (MG-REQ-1355.2).
fn is_unchanged(
    stores: &Stores<'_>,
    ctx: &Ctx<'_>,
    read: &Read,
    schema: &SchemaRef,
) -> Result<bool, FileLoadError> {
    if ctx.committed || ctx.step.resumed.is_some() || read.widens {
        return Ok(false);
    }
    let current = columns_at(stores.raw, &ctx.current, ctx.raw_version.as_ref())?;
    Ok(current.is_some_and(|current| holds(&current.schema(), schema)))
}

/// The rows the load committed to `__changes` that are not deletes, less those of the files
/// `again`, whose rows leave it, with the columns of `schema`.
fn loaded(
    stores: &Stores<'_>,
    ctx: &Ctx<'_>,
    again: &BTreeSet<String>,
    schema: &SchemaRef,
) -> Result<RecordBatch, FileLoadError> {
    let error = |error| rows_error(ctx.load, error);
    let own = of_load(&ctx.step.load_id);
    let rows = rows_at(
        stores.raw,
        &ctx.changes,
        ctx.raw_version.as_ref(),
        Some(&own),
    )?;
    let mut loaded = Vec::new();
    for batch in rows.into_iter().flatten() {
        let batch = live_rows(&read_back(batch)?).map_err(error)?;
        let files = texts(&batch, FILE_COLUMNS[0]).map_err(error)?;
        let kept: BooleanArray = files
            .iter()
            .map(|file| Some(file.as_ref().is_none_or(|file| !again.contains(file))))
            .collect();
        loaded.push(filter_record_batch(&batch, &kept).map_err(error)?);
    }
    Ok(widened(&loaded, schema).map_err(error)?)
}

/// The rows of the current table of the files `leaving` that other loads wrote, with the
/// columns of `schema`.
fn gone(
    stores: &Stores<'_>,
    ctx: &Ctx<'_>,
    leaving: &Leaving,
    schema: &SchemaRef,
) -> Result<RecordBatch, FileLoadError> {
    let error = |error| rows_error(ctx.load, error);
    let mut gone = Vec::new();
    if let Some(files) = leaving.files().map_err(error)? {
        let version = ctx.load.raw_version.as_ref();
        let files = RowFilter::Keys(files);
        let rows = rows_at(stores.raw, &ctx.current, version, Some(&files))?;
        for batch in rows.into_iter().flatten() {
            let batch = read_back(batch)?;
            let others: BooleanArray = load_ids(&batch)
                .map_err(error)?
                .iter()
                .map(|id| Some(*id != ctx.step.load_id))
                .collect();
            gone.push(filter_record_batch(&batch, &others).map_err(error)?);
        }
    }
    Ok(widened(&gone, schema).map_err(error)?)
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
