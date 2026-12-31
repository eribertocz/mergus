//! Reading the files of a load, a part each (MG-REQ-0453.4, MG-REQ-0453.5), and its commit with
//! its registry rows (MG-REQ-0457, MG-REQ-0458, MG-REQ-0469).

use mergus_contracts::Text;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use arrow::array::{RecordBatch, RecordBatchIterator};
use arrow::compute::concat_batches;
use arrow::datatypes::SchemaRef;
use mergus_adapter::{BatchStream, RowFilter, WriteMode};
use mergus_ports::{DatabaseConnection, FileSystem};
use mergus_source::{FileOptions, RawNames, Vanished, read_file};

use crate::chunk_rows::count;
use crate::file_current::{Leaving, final_rows};
use crate::file_error::FileLoadError;
use crate::file_load::{FileLoad, FileOutcome, FilePorts, rows_error};
use crate::file_notices::{notices, unread_sheets};
use crate::file_pii::FilePii;
use crate::file_plan::{Action, Plan, Planned, sha256};
use crate::file_prepare::{Prepared, prepare};
use crate::file_registry::{FileRecord, FileStatus};
use crate::file_rows::{RawTypes, file_rows, widened};
use crate::file_sample::sampled;
use crate::file_step::FileStep;
use crate::file_types::raw_types;
use crate::held::Detected;
use crate::raw_reads::{columns_at, read as read_back, rows_at};
use crate::raw_rows::{holds, raw_schema};
use crate::room::check_room;
use crate::unclassified::check_classified;
use crate::{RawError, Stores, file_excel, file_forms};

/// What a file load reads and writes, and how far it went.
pub(crate) struct Ctx<'a> {
    /// The table's options.
    pub(crate) options: &'a FileOptions,
    /// The load.
    pub(crate) load: &'a FileLoad<'a>,
    /// Its identity.
    pub(crate) step: &'a FileStep<'a>,
    /// The `[pii]` decisions of its table (MG-REQ-1031).
    pub(crate) pii: &'a FilePii<'a>,
    /// `__changes` inside the store.
    pub(crate) changes: String,
    /// The current table inside the store.
    pub(crate) current: String,
    /// The raw columns of the table and the names the load gives (MG-REQ-0455).
    pub(crate) names: RawNames,
}

/// The files a load read.
#[derive(Default)]
pub(crate) struct Read {
    /// The rows of `mergus.load_files` of the files read, by path.
    pub(crate) records: BTreeMap<String, FileRecord>,
    /// The rows read.
    pub(crate) rows: i64,
    /// The schema of the raw tables; `None` when the table has no column yet.
    pub(crate) schema: Option<SchemaRef>,
    /// The files that gave a row, in the order they were read.
    pub(crate) kept: Vec<String>,
    /// Whether the load adds a raw column `__changes` does not have yet: the rows it writes add
    /// it (MG-REQ-0285.1).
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
        if rows > 0 {
            self.kept.push(planned.file.path.clone());
        }
        self.rows += rows;
    }
}

/// Reads the files of `plan` to read, in the order of their paths, and keeps the rows of each
/// one as a part of the load. A file an unfinished load read is not read again when its bytes
/// are the same (MG-REQ-0453.4).
pub(crate) fn read_files(
    stores: &Stores<'_>,
    ports: FilePorts<'_>,
    ctx: &mut Ctx<'_>,
    plan: &Plan,
    history: Option<&RecordBatch>,
    held: Option<RawTypes>,
) -> Result<Read, FileLoadError> {
    room(stores, ctx, plan)?;
    let mut connection = ports.database.connect_files(ctx.load.directory)?;
    let connection = connection.as_mut();
    let files = prepare_all((connection, ports.fs), ctx, plan)?;
    if files.is_empty() && history.is_none() {
        return Ok(Read::default());
    }
    let types = raw_types(ctx.options, &files, held.as_ref())?;
    let sampled = sampled(stores, (connection, ports.fs), ctx, &files, types)?;
    let (types, source, mut ahead) = (sampled.types, sampled.source, sampled.ahead);
    let schema = raw_schema(&source);
    let mut read = Read {
        schema: Some(Arc::clone(&schema)),
        widens: held.as_ref().is_some_and(|held| held.len() != types.len()),
        notices: notices(ctx.options, &files, held.as_ref(), &types),
        unread: unread_sheets(&files),
        detected: sampled.detected,
        ..Read::default()
    };
    for (index, file) in files.iter().enumerate() {
        if stores
            .cancel
            .is_some_and(mergus_ports::CancelToken::is_cancelled)
        {
            return Err(FileLoadError::Cancelled);
        }
        let planned = &file.planned;
        let name = (planned.file.path.as_str(), planned.hash.as_str());
        let rows = match kept_rows(ctx, name, &schema)? {
            Some(rows) => rows,
            None => {
                let rows = match ahead.remove(&index) {
                    Some(rows) => rows,
                    None => read_one(connection, ports.fs, ctx, file, (&types, &source))?,
                };
                keep_file(ctx, &read, name, &rows)?
            }
        };
        let lacks = file.lacks(&types);
        if !lacks.is_empty() {
            read.missing.push((planned.file.path.clone(), lacks));
        }
        let dialect = file.dialect.as_ref().map(mergus_source::Dialect::to_json);
        read.add(planned, rows, dialect);
    }
    Ok(read)
}

/// Checks that the disk has room for the files of `plan` that are not kept yet, which take there
/// about what they take now (MG-REQ-0469.5).
fn room(stores: &Stores<'_>, ctx: &Ctx<'_>, plan: &Plan) -> Result<(), FileLoadError> {
    let files = plan.files.iter();
    let needed = files
        .filter(|planned| planned.action == Action::Read)
        .map(|planned| planned.file.size)
        .sum();
    if ctx.step.resumed {
        return Ok(());
    }
    let table = (ctx.load.source.name.as_str(), ctx.load.table.name.as_str());
    Ok(check_room(stores.parts, table, needed)?)
}

/// The files of `plan` to read, prepared. A Parquet file keeps the columns of the projection and
/// the key (MG-REQ-0454.3).
fn prepare_all(
    (connection, fs): (&mut dyn DatabaseConnection, &dyn FileSystem),
    ctx: &mut Ctx<'_>,
    plan: &Plan,
) -> Result<Vec<Prepared>, FileLoadError> {
    let wanted: Option<BTreeSet<String>> = ctx
        .load
        .projection
        .map(|columns| columns.iter().chain(&ctx.load.table.key).cloned().collect());
    let files = plan.files.iter();
    files
        .filter(|planned| planned.action == Action::Read)
        .map(|planned| {
            prepare(
                (&mut *connection, fs),
                (ctx.load.directory, ctx.options, ctx.pii),
                planned.clone(),
                wanted.as_ref(),
                &mut ctx.names,
            )
        })
        .collect()
}

/// The rows that an unfinished load kept of the file `name`, a path and the hash of its bytes, with
/// columns of `schema`; `None` when it must be read.
fn kept_rows(
    ctx: &Ctx<'_>,
    name: (&str, &str),
    schema: &SchemaRef,
) -> Result<Option<i64>, FileLoadError> {
    let parts = ctx.step.parts.borrow();
    let part = parts.file(name, schema).map_err(FileLoadError::Parts)?;
    Ok(part.map(|part| part.rows))
}

/// Keeps `rows`, those of the file `name`, a path and the hash of its bytes, until the load is in
/// the store; returns their number.
fn keep_file(
    ctx: &Ctx<'_>,
    read: &Read,
    name: (&str, &str),
    rows: &RecordBatch,
) -> Result<i64, FileLoadError> {
    if rows.num_rows() == 0 {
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
    ctx.step.keep(name, rows).map_err(FileLoadError::Parts)?;
    Ok(count(rows))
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

/// The commit of the load, which adds its rows, changes the current table by file and holds its
/// marks (MG-REQ-0469, MG-REQ-0457, MG-REQ-0458, MG-REQ-0542.1).
pub(crate) fn finish(
    stores: &mut Stores<'_>,
    ctx: &mut Ctx<'_>,
    plan: &Plan,
    mut read: Read,
) -> Result<FileOutcome, FileLoadError> {
    if let Some(schema) = read.schema.clone() {
        rewrite(stores, ctx, plan, &read, &schema)?;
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
    let version = ctx
        .step
        .register(stores, read.rows, &records, ctx.names.given())?;
    Ok(FileOutcome {
        load_id: ctx.step.load_id.clone(),
        resumed: ctx.step.resumed,
        mode: ctx.step.mode,
        version,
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

/// Appends the rows of the load to `__changes`, with its deletes, and changes the rows of the
/// current table of the files, or of the keys, the load touched (MG-REQ-0457, MG-REQ-0518.1,
/// MG-REQ-0460.4).
fn rewrite(
    stores: &mut Stores<'_>,
    ctx: &Ctx<'_>,
    plan: &Plan,
    read: &Read,
    schema: &SchemaRef,
) -> Result<(), FileLoadError> {
    let load = ctx.load;
    let error = |error| rows_error(load, error);
    let step = ctx.step;
    let leaving = leaving(plan, ctx.options.vanished);
    if leaving.is_empty() && is_unchanged(stores, ctx, read, schema)? {
        return Ok(());
    }
    let loaded = loaded(ctx, read, schema)?;
    let gone = gone(stores, ctx, &leaving, schema)?;
    let key = &load.table.key;
    let rows = final_rows(&gone, &loaded, &leaving, key, &step.metadata())
        .map_err(error)?
        .map_err(|repeated| RawError::RepeatedKey {
            source_name: load.source.name.clone(),
            table: load.table.name.clone(),
            key: repeated.key,
        })?;
    let added = concat_batches(schema, [&loaded, &rows.deletes]).map_err(error)?;
    if added.num_rows() != 0 || read.widens {
        let written = stores
            .store
            .write(&ctx.changes, WriteMode::Append, stream(added));
        written.map_err(RawError::Storage)?;
    }
    let (replaced, current) = (stream(rows.replaced), stream(rows.current));
    let version = load.version.as_ref();
    let written = stores
        .store
        .write_rows(&ctx.current, version, &rows.key, replaced, current);
    Ok(written.map_err(RawError::Storage)?)
}

/// Whether the load changes nothing in raw: no file gave a row, and the current table already
/// holds each column of `schema`. It then writes nothing of raw (MG-REQ-1355.2).
fn is_unchanged(
    stores: &Stores<'_>,
    ctx: &Ctx<'_>,
    read: &Read,
    schema: &SchemaRef,
) -> Result<bool, FileLoadError> {
    if !read.kept.is_empty() || read.widens {
        return Ok(false);
    }
    let version = ctx.load.version.as_ref();
    let current = columns_at(stores.store, &ctx.current, version)?;
    Ok(current.is_some_and(|current| holds(&current.schema(), schema)))
}

/// The rows of the files the load read, in the order of their paths, with the columns of
/// `schema`.
fn loaded(ctx: &Ctx<'_>, read: &Read, schema: &SchemaRef) -> Result<RecordBatch, FileLoadError> {
    let parts = ctx.step.parts.borrow();
    let mut loaded = Vec::new();
    for path in &read.kept {
        loaded.extend(parts.rows_of(path).map_err(FileLoadError::Parts)?);
    }
    Ok(widened(&loaded, schema).map_err(|error| rows_error(ctx.load, error))?)
}

/// `rows` as a stream.
fn stream(rows: RecordBatch) -> BatchStream {
    let schema = rows.schema();
    Box::new(RecordBatchIterator::new([Ok(rows)], schema))
}

/// The rows of the current table of the files `leaving`, with the columns of `schema`.
fn gone(
    stores: &Stores<'_>,
    ctx: &Ctx<'_>,
    leaving: &Leaving,
    schema: &SchemaRef,
) -> Result<RecordBatch, FileLoadError> {
    let error = |error| rows_error(ctx.load, error);
    let mut gone = Vec::new();
    if let Some(files) = leaving.files().map_err(error)? {
        let version = ctx.load.version.as_ref();
        let files = RowFilter::Keys(files);
        let rows = rows_at(stores.store, &ctx.current, version, Some(&files))?;
        for batch in rows.into_iter().flatten() {
            gone.push(read_back(batch)?);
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
