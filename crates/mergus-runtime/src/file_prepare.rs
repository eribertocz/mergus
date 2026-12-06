//! The columns of each file a load reads, and the raw types they take (MG-REQ-0454,
//! MG-REQ-0455, MG-REQ-0456).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use mergus_ports::DatabaseConnection;
use mergus_source::{
    Dialect, FileColumn, FileFormat, FileOptions, FileScan, ReadColumn, common_type, file_columns,
    hive_partitions, lossless, raw_columns, sniff_dialect,
};

use crate::file_error::FileLoadError;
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
    /// Its columns, each with its raw name.
    pub(crate) columns: Vec<(FileColumn, String)>,
    /// Its hive columns: raw name and value.
    pub(crate) hive: Vec<(String, String)>,
}

impl Prepared {
    /// The scan of the file.
    pub(crate) fn scan<'a>(&'a self, options: &'a FileOptions) -> FileScan<'a> {
        FileScan {
            path: &self.path,
            relative: &self.planned.file.path,
            format: options.format,
            csv: &options.csv,
        }
    }

    /// The columns to read, with the raw types of `types`.
    pub(crate) fn reads(&self, types: &RawTypes) -> Vec<ReadColumn> {
        self.columns
            .iter()
            .filter_map(|(column, raw)| {
                let (_, data_type) = types.iter().find(|(name, _)| name == raw)?;
                Some(ReadColumn {
                    name: column.name.clone(),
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

/// Prepares `planned`, a file under `directory` to read: its dialect, columns and raw names;
/// a Parquet file keeps only the columns `wanted`, when given (MG-REQ-0454.3).
pub(crate) fn prepare(
    connection: &mut dyn DatabaseConnection,
    directory: &Path,
    options: &FileOptions,
    planned: Planned,
    wanted: Option<&BTreeSet<String>>,
) -> Result<Prepared, FileLoadError> {
    let mut prepared = Prepared {
        path: directory.join(&planned.file.path),
        planned,
        dialect: None,
        columns: Vec::new(),
        hive: Vec::new(),
    };
    if options.hive_partitioning {
        prepared.hive = hive_partitions(&prepared.planned.file.path, &options.rename)?
            .into_iter()
            .map(|(column, value)| (column.raw, value))
            .collect();
    }
    if prepared.planned.file.size == 0 {
        // An empty file gives zero rows and no column (MG-REQ-0454.5).
        return Ok(prepared);
    }
    let scan = prepared.scan(options);
    let dialect = match options.format {
        FileFormat::Csv => Some(sniff_dialect(connection, scan)?),
        FileFormat::Json | FileFormat::Parquet => None,
    };
    let columns = file_columns(connection, scan, dialect.as_ref())?;
    let names: Vec<String> = columns.iter().map(|column| column.name.clone()).collect();
    let raw = raw_columns(&prepared.planned.file.path, &names, &options.rename)?;
    prepared.columns = columns
        .into_iter()
        .zip(raw)
        .map(|(column, raw)| (column, raw.raw))
        .filter(|(_, raw)| {
            options.format != FileFormat::Parquet
                || wanted.is_none_or(|wanted| wanted.contains(raw))
        })
        .collect();
    prepared.dialect = dialect;
    Ok(prepared)
}

/// The raw types of a load: those `held` by raw, followed by the columns raw lacks, each of
/// the type `columns` declares, else the narrowest type every file's type of it casts to,
/// else `VARCHAR` (MG-REQ-0456.1, MG-REQ-0456.2, MG-REQ-0456.4). With held types, a Parquet
/// column whose type does not widen losslessly to its raw type fails (MG-REQ-0456.3).
pub(crate) fn raw_types(
    connection: &mut dyn DatabaseConnection,
    options: &FileOptions,
    files: &[Prepared],
    held: Option<&RawTypes>,
) -> Result<RawTypes, FileLoadError> {
    let mut types: RawTypes = held.cloned().unwrap_or_default();
    if let Some(held) = held {
        incompatible(options, files, held)?;
    }
    let (order, mut found) = inferred(connection, files, &types)?;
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
    }
    Ok(types)
}

/// The type found for each column a load adds: `None` while no file gives one.
type Found = BTreeMap<String, Option<String>>;

/// The columns of `files` that `known` lacks, in the order they are first found, each with
/// the narrowest type every file's type of it casts to, `None` when no file gives one
/// (MG-REQ-0456.2).
fn inferred(
    connection: &mut dyn DatabaseConnection,
    files: &[Prepared],
    known: &RawTypes,
) -> Result<(Vec<String>, Found), FileLoadError> {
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
                Some(known) => common_type(connection, &known, &column.data_type)?,
                None => column.data_type.clone(),
            };
            found.insert(raw.clone(), Some(next));
        }
    }
    Ok((order, found))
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
