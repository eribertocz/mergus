//! The columns of each file a load reads, and the raw types they take (MG-REQ-0454,
//! MG-REQ-0455, MG-REQ-0456).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use mergus_ports::{DatabaseConnection, FileSystem};
use mergus_source::{
    Assigned, Dialect, FileColumn, FileFormat, FileOptions, FileReadError, FileScan, RawNames,
    ReadColumn, common_type, file_columns, hive_partitions, json_layout, lossless,
    refuse_encrypted, sniff_dialect, sql_type,
};

use crate::file_error::FileLoadError;
use crate::file_pii::{FilePii, Pseudonymized};
use crate::file_plan::Planned;
use crate::file_rows::RawTypes;

/// The type of a column no file gives a type, and of hive columns (MG-REQ-0456.2).
const VARCHAR: &str = "VARCHAR";

/// A file to read, with its dialect, its columns and their raw names, and its hive columns.
#[derive(Clone, Debug)]
pub(crate) struct Prepared {
    /// The file and its hash.
    pub(crate) planned: Planned,
    /// Its absolute path.
    pub(crate) path: PathBuf,
    /// The CSV dialect it is read with.
    pub(crate) dialect: Option<Dialect>,
    /// Its columns read, each with its raw name: not those decided `block` (MG-REQ-1031).
    pub(crate) columns: Vec<(FileColumn, String)>,
    /// Every column of the file kept, read or not, in its order.
    pub(crate) fields: Vec<FileColumn>,
    /// Its columns decided `pseudonymize`, read as `VARCHAR` (MG-REQ-1033).
    pub(crate) pseudonymized: Vec<Pseudonymized>,
    /// Its hive columns: raw name and value.
    pub(crate) hive: Vec<(String, String)>,
    /// A JSON file holding one top-level array (MG-REQ-0454.2).
    pub(crate) json_array: bool,
}

impl Prepared {
    /// The scan of the file.
    pub(crate) fn scan<'a>(&'a self, options: &'a FileOptions) -> FileScan<'a> {
        FileScan {
            path: &self.path,
            relative: &self.planned.file.path,
            format: options.format,
            csv: &options.csv,
            json_array: self.json_array,
        }
    }

    /// Every column of the file, in its order.
    pub(crate) fn fields(&self) -> Vec<FileColumn> {
        self.fields.clone()
    }

    /// The columns to read, with the raw types of `types`.
    pub(crate) fn reads(&self, types: &RawTypes) -> Vec<ReadColumn> {
        self.columns
            .iter()
            .filter_map(|(column, raw)| {
                let (_, data_type) = types.iter().find(|(name, _)| name == raw)?;
                Some(ReadColumn {
                    name: column.name.clone(),
                    file_type: column.data_type.clone(),
                    raw: raw.clone(),
                    data_type: data_type.clone(),
                })
            })
            .collect()
    }

    /// The raw columns of `types` the file lacks (MG-REQ-0456.4); none for a file without
    /// any column.
    pub(crate) fn lacks(&self, types: &RawTypes) -> Vec<String> {
        if self.columns.is_empty() {
            return Vec::new();
        }
        types
            .iter()
            .map(|(name, _)| name)
            .filter(|name| {
                !self.columns.iter().any(|(_, raw)| raw == *name)
                    && !self.hive.iter().any(|(raw, _)| raw == *name)
            })
            .cloned()
            .collect()
    }
}

/// Prepares `planned`, a file under `directory` to read: its dialect, columns and raw names,
/// given by `names` to every name of the file in field order, then to its hive columns
/// (MG-REQ-0455.3); a Parquet file keeps only the columns `wanted`, when given
/// (MG-REQ-0454.3). The raw columns of the columns kept are added to `names`. A column `pii`
/// blocks is not read and takes no raw name (MG-REQ-1031).
pub(crate) fn prepare(
    (connection, fs): (&mut dyn DatabaseConnection, &dyn FileSystem),
    (directory, options, pii): (&Path, &FileOptions, &FilePii<'_>),
    planned: Planned,
    wanted: Option<&BTreeSet<String>>,
    names: &mut RawNames,
) -> Result<Prepared, FileLoadError> {
    let mut prepared = Prepared {
        path: directory.join(&planned.file.path),
        planned,
        dialect: None,
        columns: Vec::new(),
        fields: Vec::new(),
        pseudonymized: Vec::new(),
        hive: Vec::new(),
        json_array: false,
    };
    let hive = if options.hive_partitioning {
        hive_partitions(&prepared.planned.file.path)
    } else {
        Vec::new()
    };
    let file = prepared.planned.file.path.clone();
    let hive_names: Vec<String> = hive.iter().map(|(name, _)| name.clone()).collect();
    if prepared.planned.file.size == 0 {
        // An empty file gives zero rows and no column (MG-REQ-0454.5).
        let assigned = names.assign(&file, &hive_names, &options.rename);
        prepared.hive = kept_hive(names, assigned, hive);
        return Ok(prepared);
    }
    let dialect = layout((&mut *connection, fs), options, &mut prepared)?;
    let scan = prepared.scan(options);
    let (named, hive_assigned) = named_columns(
        connection,
        (scan, dialect.as_ref(), pii),
        (&hive_names, wanted, &options.rename),
        names,
    )?;
    prepared.columns = named.columns;
    prepared.fields = named.fields;
    prepared.pseudonymized = named.pseudonymized;
    prepared.hive = kept_hive(names, hive_assigned, hive);
    prepared.dialect = dialect;
    Ok(prepared)
}

/// The columns of a file: those read, each with its raw name, every column kept, and those
/// pseudonymized.
#[derive(Default)]
struct Named {
    columns: Vec<(FileColumn, String)>,
    fields: Vec<FileColumn>,
    pseudonymized: Vec<Pseudonymized>,
}

/// The columns of the file of `scan` with their raw names, given by `names` to every name of
/// the file, by `rename`, then to `hive`, its hive names, and the hive columns' raw names; a Parquet file
/// keeps only the columns `wanted`, when given (MG-REQ-0454.3). The raw columns of the columns
/// read are added to `names`. `pii` names columns by their raw names (MG-REQ-0455.5): a column
/// it blocks, or a new one it flags by name (MG-REQ-0406.1), is not read, though a CSV file
/// keeps it among its fields, whose types are given in order; a file that lacks a decided
/// column fails (MG-REQ-1031.1).
fn named_columns(
    connection: &mut dyn DatabaseConnection,
    (scan, dialect, pii): (FileScan<'_>, Option<&Dialect>, &FilePii<'_>),
    (hive, wanted, rename): (
        &[String],
        Option<&BTreeSet<String>>,
        &BTreeMap<String, String>,
    ),
    names: &mut RawNames,
) -> Result<(Named, Vec<Assigned>), FileLoadError> {
    let mut assigned: Vec<Assigned> = Vec::new();
    let mut flags: Vec<bool> = Vec::new();
    let mut keep = |all: &[String]| {
        let every: Vec<String> = all.iter().chain(hive).cloned().collect();
        assigned = names.assign(scan.relative, &every, rename);
        flags = assigned
            .iter()
            .take(all.len())
            .map(|field| described(scan.format, (pii, wanted), &field.column.raw))
            .collect();
        flags.clone()
    };
    let columns = file_columns(connection, scan, dialect, &mut keep)?;
    let raw: Vec<String> = assigned
        .iter()
        .map(|field| field.column.raw.clone())
        .collect();
    pii.check(scan.relative, &raw)?;
    let hive_assigned = assigned.split_off(flags.len());
    let kept: Vec<Assigned> = assigned
        .into_iter()
        .zip(&flags)
        .filter_map(|(field, kept)| kept.then_some(field))
        .take(columns.len())
        .collect();
    let mut named = Named::default();
    for (column, field) in columns.into_iter().zip(kept) {
        named.fields.push(column.clone());
        let raw = field.column.raw.clone();
        if pii.blocked(&raw) || (field.new && pii.held_by_name(&raw)) {
            continue;
        }
        if let Some(form) = pii.pseudonymized(&raw) {
            named.pseudonymized.push((raw.clone(), form));
        }
        named.columns.push((column, raw));
        names.keep(field);
    }
    Ok((named, hive_assigned))
}

/// Whether the column of raw name `raw` of a file of `format` is described: a CSV file keeps
/// every field, whose types are given in order; another file leaves out a column `pii`
/// blocks, and a Parquet file the columns not `wanted`, when given (MG-REQ-0454.3,
/// MG-REQ-1031).
fn described(
    format: FileFormat,
    (pii, wanted): (&FilePii<'_>, Option<&BTreeSet<String>>),
    raw: &String,
) -> bool {
    match format {
        FileFormat::Csv => true,
        FileFormat::Json => !pii.blocked(raw),
        FileFormat::Parquet => {
            !pii.blocked(raw) && wanted.is_none_or(|wanted| wanted.contains(raw))
        }
    }
}

/// Adds the hive columns `assigned` to `names`, and returns each one's raw name with its
/// value of `hive`.
fn kept_hive(
    names: &mut RawNames,
    assigned: Vec<Assigned>,
    hive: Vec<(String, String)>,
) -> Vec<(String, String)> {
    assigned
        .into_iter()
        .zip(hive)
        .map(|(assigned, (_, value))| {
            let raw = assigned.column.raw.clone();
            names.keep(assigned);
            (raw, value)
        })
        .collect()
}

/// Checks the layout of `prepared` before it is read: the dialect of a CSV file, the lines or
/// array of a JSON file, an encrypted Parquet footer (MG-REQ-0454).
fn layout(
    (connection, fs): (&mut dyn DatabaseConnection, &dyn FileSystem),
    options: &FileOptions,
    prepared: &mut Prepared,
) -> Result<Option<Dialect>, FileLoadError> {
    let scan = prepared.scan(options);
    Ok(match options.format {
        FileFormat::Csv => Some(sniff_dialect(connection, scan)?),
        FileFormat::Json => {
            prepared.json_array = json_layout(connection, scan)?;
            None
        }
        FileFormat::Parquet => {
            refuse_encrypted(fs, scan)?;
            None
        }
    })
}

/// The raw types of a load: those `held` by raw, followed by the columns raw lacks, each of
/// the type `columns` declares, else the narrowest type every file's type of it widens to,
/// else `VARCHAR` (MG-REQ-0456.1, MG-REQ-0456.2, MG-REQ-0456.4). With held types, a Parquet
/// column whose type does not widen losslessly to its raw type fails (MG-REQ-0456.3).
pub(crate) fn raw_types(
    options: &FileOptions,
    files: &[Prepared],
    held: Option<&RawTypes>,
) -> Result<RawTypes, FileLoadError> {
    let mut types: RawTypes = held.cloned().unwrap_or_default();
    if let Some(held) = held {
        incompatible(options, files, held)?;
    }
    let (order, mut found) = inferred(files, &types);
    for raw in order {
        let inferred = found.remove(&raw).flatten();
        let data_type = options
            .columns
            .get(&raw)
            .cloned()
            .or(inferred)
            .unwrap_or_else(|| VARCHAR.to_owned());
        types.push((raw, data_type));
    }
    for (raw, data_type) in &mut types {
        if let Some(declared) = options.columns.get(raw) {
            data_type.clone_from(declared);
        }
        // MG-REQ-1031.3: a pseudonym is a `VARCHAR`.
        if files
            .iter()
            .any(|file| file.pseudonymized.iter().any(|(name, _)| name == raw))
        {
            VARCHAR.clone_into(data_type);
        }
    }
    declared_types(options, files)?;
    Ok(types)
}

/// The type found for each column a load adds: `None` while no file gives one.
type Found = BTreeMap<String, Option<String>>;

/// The columns of `files` that `known` lacks, in the order they are first found, each with
/// the narrowest type every file's type of it casts to, `None` when no file gives one
/// (MG-REQ-0456.2).
fn inferred(files: &[Prepared], known: &RawTypes) -> (Vec<String>, Found) {
    let mut found: BTreeMap<String, Option<String>> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    for file in files {
        let hive = file.hive.iter().map(|(raw, _)| (raw, None));
        let columns = file.columns.iter().map(|(column, raw)| (raw, Some(column)));
        for (raw, column) in columns.chain(hive) {
            if known.iter().any(|(name, _)| name == raw) {
                continue;
            }
            if !found.contains_key(raw) {
                order.push(raw.clone());
                found.insert(raw.clone(), None);
            }
            let Some(column) = column.filter(|column| column.has_values) else {
                continue;
            };
            let next = match found.get(raw).cloned().flatten() {
                Some(known) => common_type(&known, &column.data_type),
                None => column.data_type.clone(),
            };
            found.insert(raw.clone(), Some(next));
        }
    }
    (order, found)
}

/// Fails, naming a file that has the column, when a type `columns` declares cannot be
/// written into SQL (MG-REQ-0007).
fn declared_types(options: &FileOptions, files: &[Prepared]) -> Result<(), FileLoadError> {
    for (raw, data_type) in &options.columns {
        if sql_type(data_type).is_some() {
            continue;
        }
        let file = files
            .iter()
            .find(|file| file.columns.iter().any(|(_, name)| name == raw))
            .map_or_else(String::new, |file| file.planned.file.path.clone());
        return Err(FileReadError::Malformed {
            file,
            message: format!("`{data_type}` is not a DuckDB type"),
        }
        .into());
    }
    Ok(())
}

/// The first Parquet column of `files` whose type does not widen losslessly to the type raw
/// holds (MG-REQ-0456.3); a column of `columns` takes its declared type in every load.
fn incompatible(
    options: &FileOptions,
    files: &[Prepared],
    held: &RawTypes,
) -> Result<(), FileLoadError> {
    if options.format != FileFormat::Parquet {
        return Ok(());
    }
    for file in files {
        for (column, raw) in &file.columns {
            if options.columns.contains_key(raw) {
                continue;
            }
            let Some((_, raw_type)) = held.iter().find(|(name, _)| name == raw) else {
                continue;
            };
            if !lossless(&column.data_type, raw_type) {
                return Err(FileLoadError::Incompatible {
                    file: file.planned.file.path.clone(),
                    column: raw.clone(),
                    raw_type: raw_type.clone(),
                    file_type: column.data_type.clone(),
                });
            }
        }
    }
    Ok(())
}
