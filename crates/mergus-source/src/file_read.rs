//! Reading one file of a file table with DuckDB, strictly (MG-REQ-0454).

use mergus_contracts::{Text, Told, displayed, text};
use std::path::Path;

use arrow::array::{Array, AsArray, RecordBatch};
use arrow::compute::cast;
use arrow::datatypes::DataType;
use mergus_ports::{
    DatabaseConnection, Message, PortError, SqlText, SqlValue, message, quote_identifier, sql,
};

use crate::excel::ExcelError;
use crate::file_names::names_in_file;
use crate::file_options::{CsvOptions, FileFormat};
use crate::file_sql::{csv_options, csv_types, selection, source};

/// The raw name and the raw type of the column at `position` of `columns`, as the read
/// gives it in text; empty when it names none.
fn unfit<'a>(columns: &'a [ReadColumn], position: &str) -> (&'a str, &'a str) {
    position
        .parse::<usize>()
        .ok()
        .and_then(|position| columns.get(position))
        .map_or(("", ""), |read| {
            (read.raw.as_str(), read.data_type.as_str())
        })
}

/// The column the read adds to give the position of the first column of a row whose value
/// does not cast.
const BAD: &str = "__mergus_bad";

/// One file to read: its absolute path, its path relative to the location, its format and
/// the table's CSV keys.
#[derive(Clone, Copy, Debug)]
pub struct FileScan<'a> {
    /// The absolute path DuckDB reads.
    pub path: &'a Path,
    /// The path relative to the location, which errors name.
    pub relative: &'a str,
    /// The format of the table.
    pub format: FileFormat,
    /// The CSV keys of the table.
    pub csv: &'a CsvOptions,
    /// A JSON file holding one top-level array of objects, rather than one object per line
    /// (MG-REQ-0454.2); see [`crate::json_layout`].
    pub json_array: bool,
}

/// The CSV dialect a file was read with (MG-REQ-0454.1, MG-REQ-0458).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dialect {
    /// The delimiter.
    pub delimiter: String,
    /// The quote.
    pub quote: String,
    /// The escape.
    pub escape: String,
    /// Whether the file has a header.
    pub header: bool,
    /// The encoding.
    pub encoding: String,
}

impl Dialect {
    /// The JSON `{delimiter, quote, escape, header, encoding}` of `ops.load_files.dialect`.
    #[must_use]
    pub fn to_json(&self) -> String {
        serde_json::json!({
            "delimiter": self.delimiter,
            "quote": self.quote,
            "escape": self.escape,
            "header": self.header,
            "encoding": self.encoding,
        })
        .to_string()
    }
}

/// One column of a file: its name in the file, its DuckDB type and whether any of its values
/// is not NULL (MG-REQ-0456.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileColumn {
    /// The name in the file, or the declared `names` entry of a CSV file without header.
    pub name: String,
    /// The DuckDB type DuckDB infers or the footer gives.
    pub data_type: String,
    /// Whether some value is not NULL.
    pub has_values: bool,
}

/// A column to read: the name in the file, its type there, the raw name and the raw type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadColumn {
    /// The name in the file, as [`FileColumn::name`].
    pub name: String,
    /// Its type in the file, as [`FileColumn::data_type`].
    pub file_type: String,
    /// The raw name.
    pub raw: String,
    /// The raw DuckDB type.
    pub data_type: String,
}

/// Why a file could not be read.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum FileReadError {
    /// A malformed record, a record with too many or too few fields, or a value that does not
    /// cast to its column's type (`MG-0417`, MG-REQ-0454).
    Malformed {
        /// The file, relative to the location.
        file: String,
        /// What is wrong, with the line or the record.
        message: Text,
    },
    /// An encrypted Parquet file (`MG-0418`, MG-REQ-0454.3).
    Encrypted {
        /// The file, relative to the location.
        file: String,
    },
    /// An Excel file, or a table of files, that cannot be read as declared (`MG-0421` to
    /// `MG-0428`, MG-REQ-0461 to MG-REQ-0464).
    Excel(#[from] ExcelError),
    /// The database failed otherwise, or the read was cancelled.
    Port(PortError),
}

impl FileReadError {
    /// Returns the `MG-####` code of the error (MG-REQ-0008), that of its port
    /// error for a port failure, `None` when it has none (MG-REQ-0153).
    #[must_use]
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::Malformed { .. } => Some("MG-0417"),
            Self::Encrypted { .. } => Some("MG-0418"),
            Self::Excel(error) => Some(error.code()),
            Self::Port(error) => error.code(),
        }
    }
}

impl Told for FileReadError {
    fn text(&self) -> Text {
        match self {
            Self::Malformed { file, message } => text!("source-malformed", file, message),
            Self::Encrypted { file } => text!("source-encrypted", file),
            Self::Excel(error) => error.text(),
            Self::Port(error) => error.text(),
        }
    }
}

displayed!(FileReadError);

/// The dialect of the CSV file of `scan`: each CSV key that is set, and DuckDB's sniffer over
/// the whole file for the others (MG-REQ-0454.1).
///
/// # Errors
///
/// Fails with [`FileReadError::Malformed`] when DuckDB cannot sniff the file.
pub fn sniff_dialect(
    connection: &mut dyn DatabaseConnection,
    scan: FileScan<'_>,
) -> Result<Dialect, FileReadError> {
    let (options, mut params) = csv_options(scan, None);
    params.insert(0, SqlValue::Text(scan.path.to_string_lossy().into_owned()));
    let sql = sql!(
        "SELECT \"Delimiter\", \"Quote\", \"Escape\", \"HasHeader\" FROM sniff_csv(?{options})",
        options
    );
    let batches = connection
        .query_arrow(&sql, &params)
        .map_err(|error| read_error(scan, error))?;
    let batch = batches
        .iter()
        .find(|batch| batch.num_rows() > 0)
        .ok_or_else(|| malformed(scan, text!("source-no-dialect")))?;
    let text = |index: usize| -> Result<String, FileReadError> {
        let column = cast(batch.column(index), &DataType::Utf8)
            .map_err(|error| malformed(scan, Text::verbatim(error.to_string())))?;
        let column = column.as_string::<i32>();
        Ok(if column.is_null(0) {
            String::new()
        } else {
            column.value(0).to_owned()
        })
    };
    let header = text(3)?;
    // The sniffer writes `(empty)` for no quote or escape.
    let character = |index: usize| -> Result<String, FileReadError> {
        let value = text(index)?;
        Ok(if value == "(empty)" {
            String::new()
        } else {
            value
        })
    };
    Ok(Dialect {
        delimiter: character(0)?,
        quote: character(1)?,
        escape: character(2)?,
        header: scan.csv.header.unwrap_or(header == "true"),
        encoding: scan.csv.encoding.clone(),
    })
}

/// The columns of the file of `scan` that `keep` keeps, by their name in the file, with
/// their types and whether each has a value; none for an empty file or one without rows
/// (MG-REQ-0454.5, MG-REQ-0456.2). `keep` is called once, with every name of the file in
/// field order as the file writes them, and says for each whether it is kept; only the columns kept are read
/// (MG-REQ-0454.3).
///
/// # Errors
///
/// Fails with [`FileReadError::Malformed`] when DuckDB cannot read the file, or a CSV file
/// without header has another number of fields than `names`.
pub fn file_columns(
    connection: &mut dyn DatabaseConnection,
    scan: FileScan<'_>,
    dialect: Option<&Dialect>,
    keep: &mut dyn FnMut(&[String]) -> Vec<bool>,
) -> Result<Vec<FileColumn>, FileReadError> {
    let (from, params) = source(scan, dialect, None);
    let all = sql!("SELECT * FROM {from}", from);
    let described = connection
        .describe(&all, &params)
        .map_err(|error| read_error(scan, error))?;
    fields(scan, dialect, described.len())?;
    let described_names = described.iter().map(|column| column.name.clone()).collect();
    let names = names_in_file(connection, scan, dialect, described_names)?;
    let flags = keep(&names);
    let kept: Vec<_> = described
        .into_iter()
        .zip(flags.iter().chain(std::iter::repeat(&false)))
        .filter_map(|(column, kept)| kept.then_some(column))
        .collect();
    let mut counts = vec![sql!("count(*)")];
    counts.extend(
        kept.iter()
            .map(|column| sql!("count({column})", column = quote_identifier(&column.name))),
    );
    let counts = SqlText::join(counts, &sql!(", "));
    let sql = sql!("SELECT {counts} FROM {from}", counts, from);
    let batches = connection
        .query_arrow(&sql, &params)
        .map_err(|error| read_error(scan, error))?;
    let counted = counted(&batches);
    if counted.first().copied().unwrap_or(0) == 0 {
        return Ok(Vec::new());
    }
    Ok(kept
        .into_iter()
        .zip(counted.iter().skip(1))
        .map(|(column, count)| FileColumn {
            name: column.name,
            data_type: column.data_type,
            has_values: *count > 0,
        })
        .collect())
}

/// Reads the file of `scan`, each of `columns` cast to its raw type and named by its raw
/// name, and calls `each` with each batch in the order of the file. A value that does not
/// cast stops the read with its record and column; no row is ever skipped (MG-REQ-0454).
///
/// # Errors
///
/// Fails with [`FileReadError::Malformed`] when a record is malformed or a value does not
/// cast, [`FileReadError::Encrypted`] for an encrypted Parquet file, and
/// [`FileReadError::Port`] when `each` or the database fails otherwise.
pub fn read_file(
    connection: &mut dyn DatabaseConnection,
    scan: FileScan<'_>,
    dialect: Option<&Dialect>,
    (fields, columns): (&[FileColumn], &[ReadColumn]),
    each: &mut dyn FnMut(RecordBatch) -> Result<(), PortError>,
) -> Result<(), FileReadError> {
    let (columns, types) = csv_types(scan.format, fields, columns);
    if columns.is_empty() {
        return Err(malformed(scan, text!("source-no-columns")));
    }
    let (from, params) = source(scan, dialect, types.as_deref());
    let (selected, bad) = selection(&columns)
        .map_err(|data_type| malformed(scan, text!("source-not-a-type", data_type)))?;
    let sql = sql!(
        "SELECT {selected}, {bad} AS {flag} FROM {from}",
        selected,
        bad,
        flag = quote_identifier(BAD),
        from
    );
    let mut record = 0_usize;
    let mut failure: Option<FileReadError> = None;
    let mut checked = |batch: RecordBatch| -> Result<(), PortError> {
        let index = batch.num_columns() - 1;
        let flags = cast(batch.column(index), &DataType::Utf8)
            .map_err(|error| PortError::Failed(Message::said(error)))?;
        let flags = flags.as_string::<i32>();
        if let Some(row) = (0..flags.len()).find(|row| !flags.is_null(*row)) {
            let (column, target) = unfit(&columns, flags.value(row));
            failure = Some(malformed(
                scan,
                text!(
                    "source-value-unfit",
                    record = record + row + 1,
                    column,
                    target
                ),
            ));
            return Err(PortError::Failed(message!("source-no-cast")));
        }
        record += batch.num_rows();
        let mut batch = batch;
        batch.remove_column(index);
        each(batch)
    };
    let result = connection.query_arrow_each(&sql, &params, &mut checked);
    if let Some(failure) = failure {
        return Err(failure);
    }
    result.map_err(|error| read_error(scan, error))
}

/// Checks that a CSV file without header has as many fields, `count`, as `names` gives.
fn fields(
    scan: FileScan<'_>,
    dialect: Option<&Dialect>,
    count: usize,
) -> Result<(), FileReadError> {
    match (scan.csv.names.as_ref(), dialect) {
        (Some(names), Some(dialect)) if !dialect.header && names.len() != count => Err(malformed(
            scan,
            text!("source-field-count", count, count2 = names.len()),
        )),
        _ => Ok(()),
    }
}

/// The counts of the one row of `batches`.
fn counted(batches: &[RecordBatch]) -> Vec<i64> {
    let Some(batch) = batches.iter().find(|batch| batch.num_rows() > 0) else {
        return Vec::new();
    };
    batch
        .columns()
        .iter()
        .map(|column| {
            cast(column, &DataType::Int64).ok().map_or(0, |column| {
                column
                    .as_primitive::<arrow::datatypes::Int64Type>()
                    .value(0)
            })
        })
        .collect()
}

/// The error of a failed statement on the file of `scan`.
pub(crate) fn read_error(scan: FileScan<'_>, error: PortError) -> FileReadError {
    match &error {
        PortError::Failed(_) | PortError::Refused(_) => malformed(scan, error.text()),
        _ => FileReadError::Port(error),
    }
}

/// A malformed file.
pub(crate) fn malformed(scan: FileScan<'_>, message: Text) -> FileReadError {
    FileReadError::Malformed {
        file: scan.relative.to_owned(),
        message,
    }
}
