//! The columns of each file a load reads, and the raw types they take (MG-REQ-0454,
//! MG-REQ-0455, MG-REQ-0456).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use mergus_ports::{DatabaseConnection, FileSystem};
use mergus_source::{
    Assigned, ColumnStats, Dialect, ExcelError, ExcelFile, FileColumn, FileFormat, FileOptions,
    FileReadError, FileScan, RawNames, ReadColumn, SOURCE_SHEET, file_columns, hive_partitions,
    json_layout, refuse_encrypted, sniff_dialect,
};

use crate::file_error::FileLoadError;
use crate::file_excel::{held_names, workbook};
use crate::file_forms::describe;
use crate::file_pii::{FilePii, Pseudonymized};
use crate::file_plan::Planned;
use crate::file_rows::RawTypes;
use crate::mask::Mask;

/// The type of a column no file gives a type, and of hive columns (MG-REQ-0456.2).
pub(crate) const VARCHAR: &str = "VARCHAR";

/// The widest type of an integer a file gives.
const HUGEINT: &str = "HUGEINT";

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
    /// Its columns masked in a `dev-*` environment (MG-REQ-1205.3).
    pub(crate) masked: BTreeSet<String>,
    /// Its hive columns: raw name and value.
    pub(crate) hive: Vec<(String, String)>,
    /// A JSON file holding one top-level array (MG-REQ-0454.2).
    pub(crate) json_array: bool,
    /// What each raw column read from a workbook, or in the forms of `decimal` and `dates`,
    /// holds (MG-REQ-0461.3, MG-REQ-0461.4).
    pub(crate) stats: BTreeMap<String, ColumnStats>,
    /// An Excel file as it was described, with the raw name of each of its columns.
    pub(crate) workbook: Option<(ExcelFile, Vec<String>)>,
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

    /// Takes the columns `pii` masks, each of the type raw holds its masked values in
    /// (MG-REQ-1205.3).
    fn mask(&mut self, pii: &FilePii<'_>) {
        for (column, raw) in &mut self.columns {
            if pii.masks(raw) {
                column.data_type = Mask::raw_type(&column.data_type);
                self.masked.insert(raw.clone());
            }
        }
        let hive = self.hive.iter().map(|(raw, _)| raw);
        self.masked
            .extend(hive.filter(|raw| pii.masks(raw)).cloned());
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
                // A masked integer of any size is read whole, and masked into a `BIGINT`.
                let text = self.stats.contains_key(raw);
                let wide = self.masked.contains(raw) && Mask::of(data_type) == Mask::Integer;
                let data_type = match (text, wide) {
                    // Read as the file writes it: the forms of the table give it its type.
                    (true, _) => VARCHAR,
                    (false, true) => HUGEINT,
                    (false, false) => data_type,
                };
                Some(ReadColumn {
                    name: column.name.clone(),
                    file_type: column.data_type.clone(),
                    raw: raw.clone(),
                    data_type: data_type.to_owned(),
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
                *name != SOURCE_SHEET
                    && !self.columns.iter().any(|(_, raw)| raw == *name)
                    && !self.hive.iter().any(|(raw, _)| raw == *name)
            })
            .cloned()
            .collect()
    }

    /// The file `planned` under `directory`, of which nothing is known yet.
    fn new(directory: &Path, planned: Planned) -> Self {
        Self {
            path: directory.join(&planned.file.path),
            planned,
            dialect: None,
            columns: Vec::new(),
            fields: Vec::new(),
            pseudonymized: Vec::new(),
            masked: BTreeSet::new(),
            hive: Vec::new(),
            json_array: false,
            stats: BTreeMap::new(),
            workbook: None,
        }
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
    let mut prepared = Prepared::new(directory, planned);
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
        prepared.mask(pii);
        return Ok(prepared);
    }
    if options.format == FileFormat::Excel {
        let assigned = workbook(fs, (options, pii), &mut prepared, &hive_names, names)?;
        prepared.hive = kept_hive(names, assigned, hive);
        prepared.mask(pii);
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
    describe(connection, (options, pii), &mut prepared)?;
    prepared.mask(pii);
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
    pii.check(scan.relative, &raws(&assigned))?;
    let hive_assigned = assigned.split_off(flags.len());
    unrelated(scan.relative, &assigned, held_names(names, pii, hive), pii)?;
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

/// The raw names of `assigned`.
pub(crate) fn raws(assigned: &[Assigned]) -> Vec<String> {
    let raws = assigned.iter().map(|name| name.column.raw.clone());
    raws.collect()
}

/// Fails when the columns `assigned` of `file` share none with those raw `held`, or with those a
/// decision of `pii` names: it would add empty rows (MG-REQ-0464.5).
fn unrelated(
    file: &str,
    assigned: &[Assigned],
    held: Vec<String>,
    pii: &FilePii<'_>,
) -> Result<(), FileLoadError> {
    let shares = |name: &Assigned| !name.new || pii.decisions().contains_key(&name.column.raw);
    if held.is_empty() || assigned.is_empty() || assigned.iter().any(shares) {
        return Ok(());
    }
    let columns = assigned.iter().map(|name| name.column.name.clone());
    let error = ExcelError::NothingShared {
        file: file.to_owned(),
        columns: columns.collect(),
        table: held,
    };
    Err(FileReadError::from(error).into())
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
        FileFormat::Json | FileFormat::Excel => !pii.blocked(raw),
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
        FileFormat::Excel => None,
    })
}
