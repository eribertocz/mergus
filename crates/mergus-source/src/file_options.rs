//! The options of a table of a `files` source, read from its validated source file
//! (MG-REQ-0451).

use std::collections::BTreeMap;

use mergus_project::Source;
use serde_json::{Map, Value};

use crate::excel::{ExcelOptions, TextForms};
use crate::glob::matches;

/// The format of the files of a table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileFormat {
    /// `csv`.
    Csv,
    /// `json`: one object per line, or one top-level array of objects.
    Json,
    /// `parquet`.
    Parquet,
    /// `excel`: `.xlsx`, `.xlsm`, `.xlsb` and `.xls` (MG-REQ-0461).
    Excel,
}

/// What happens to the rows of a file that no longer matches (MG-REQ-0457.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vanished {
    /// `keep`, the default: its rows stay current.
    Keep,
    /// `delete`: its rows are marked deleted.
    Delete,
}

/// The CSV keys of a table; a key that is not set is detected per file (MG-REQ-0454.1).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CsvOptions {
    /// `delimiter`.
    pub delimiter: Option<String>,
    /// `quote`.
    pub quote: Option<String>,
    /// `escape`.
    pub escape: Option<String>,
    /// `header`.
    pub header: Option<bool>,
    /// `names`, the raw names of the fields of files without header.
    pub names: Option<Vec<String>>,
    /// `null`, the text of NULL.
    pub null: Option<String>,
    /// `encoding`, `utf-8` by default.
    pub encoding: String,
    /// `dates` and `decimal` (MG-REQ-0461.4).
    pub forms: TextForms,
}

/// The options of one table of a `files` source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileOptions {
    /// The globs of `path`.
    pub globs: Vec<String>,
    /// `format`.
    pub format: FileFormat,
    /// `columns`: a raw name to the DuckDB type it always takes (MG-REQ-0456.1).
    pub columns: BTreeMap<String, String>,
    /// `rename`: a name in the file to its raw name (MG-REQ-0455.1).
    pub rename: BTreeMap<String, String>,
    /// `hive_partitioning`.
    pub hive_partitioning: bool,
    /// `vanished`.
    pub vanished: Vanished,
    /// The CSV keys.
    pub csv: CsvOptions,
    /// The Excel keys.
    pub excel: ExcelOptions,
}

impl FileOptions {
    /// Whether the table reads the visible sheet `sheet` of the file at `path`, relative to its
    /// location (MG-REQ-0462.5).
    #[must_use]
    pub fn reads_sheet(&self, path: &str, sheet: &str) -> bool {
        self.format == FileFormat::Excel
            && self.globs.iter().any(|glob| matches(glob, path))
            && self.excel.reads(sheet)
    }
}

/// The options of table `table` of the `files` source `source`, from a configuration that
/// `mergus-project` has validated; `None` when the source declares no such table or it has
/// no `path` or `format`.
#[must_use]
pub fn file_options(source: &Source, table: &str) -> Option<FileOptions> {
    let options = source
        .file
        .value
        .get("tables")
        .and_then(|tables| tables.get(table))
        .and_then(Value::as_object)?;
    let format = match options.get("format").and_then(Value::as_str)? {
        "csv" => FileFormat::Csv,
        "json" => FileFormat::Json,
        "parquet" => FileFormat::Parquet,
        "excel" => FileFormat::Excel,
        _ => return None,
    };
    let globs = match options.get("path")? {
        Value::String(glob) => vec![glob.clone()],
        Value::Array(globs) => texts(globs),
        _ => return None,
    };
    let vanished = match options.get("vanished").and_then(Value::as_str) {
        Some("delete") => Vanished::Delete,
        _ => Vanished::Keep,
    };
    Some(FileOptions {
        globs,
        format,
        columns: pairs(options.get("columns")),
        rename: pairs(options.get("rename")),
        hive_partitioning: options
            .get("hive_partitioning")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        vanished,
        csv: csv_options(options),
        excel: ExcelOptions::of(options),
    })
}

/// The CSV keys of `options`.
fn csv_options(options: &Map<String, Value>) -> CsvOptions {
    let text = |key: &str| options.get(key).and_then(Value::as_str).map(str::to_owned);
    CsvOptions {
        delimiter: text("delimiter"),
        quote: text("quote"),
        escape: text("escape"),
        header: options.get("header").and_then(Value::as_bool),
        names: options
            .get("names")
            .and_then(Value::as_array)
            .map(|names| texts(names)),
        null: text("null"),
        encoding: text("encoding").unwrap_or_else(|| "utf-8".to_owned()),
        forms: TextForms::of(options),
    }
}

/// The strings of `values`.
fn texts(values: &[Value]) -> Vec<String> {
    values
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

/// The string values of the object `value`, by key.
fn pairs(value: Option<&Value>) -> BTreeMap<String, String> {
    value
        .and_then(Value::as_object)
        .map(|object| {
            object
                .iter()
                .filter_map(|(key, value)| Some((key.clone(), value.as_str()?.to_owned())))
                .collect()
        })
        .unwrap_or_default()
}
