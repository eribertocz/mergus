//! Reading one file of a file table with DuckDB, strictly (MG-REQ-0454).

use std::path::Path;

use arrow::array::{Array, AsArray, RecordBatch};
use arrow::compute::cast;
use arrow::datatypes::DataType;
use mergus_ports::{DatabaseConnection, PortError, SqlValue, quote_identifier};

use crate::file_options::{CsvOptions, FileFormat};
use crate::file_sql::{csv_options, in_file, source, sql_text};
use crate::file_types::sql_type;

/// The column the read adds to name the first column of a row whose value does not cast.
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

/// A column to read: the name in the file, the raw name and the raw type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadColumn {
    /// The name in the file, as [`FileColumn::name`].
    pub name: String,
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
    #[error("file `{file}` cannot be read: {message}; no row of it was loaded")]
    Malformed {
        /// The file, relative to the location.
        file: String,
        /// What is wrong, with the line or the record.
        message: String,
    },
    /// An encrypted Parquet file (`MG-0418`, MG-REQ-0454.3).
    #[error("the Parquet file `{file}` is encrypted; Mergus does not read encrypted Parquet")]
    Encrypted {
        /// The file, relative to the location.
        file: String,
    },
    /// The database failed otherwise, or the read was cancelled.
    #[error(transparent)]
    Port(PortError),
}

impl FileReadError {
    /// Returns the `MG-####` code of the error (MG-REQ-0008); `None` for a port failure.
    #[must_use]
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::Malformed { .. } => Some("MG-0417"),
            Self::Encrypted { .. } => Some("MG-0418"),
            Self::Port(_) => None,
        }
    }
}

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
    let sql = format!(
        // sql: identifiers quoted by quote_identifier; the options bind every value
        "SELECT \"Delimiter\", \"Quote\", \"Escape\", \"HasHeader\" FROM sniff_csv(?{options})"
    );
    let batches = connection
        .query_arrow(&sql, &params)
        .map_err(|error| read_error(scan, error))?;
    let batch = batches
        .iter()
        .find(|batch| batch.num_rows() > 0)
        .ok_or_else(|| malformed(scan, "DuckDB found no CSV dialect".to_owned()))?;
    let text = |index: usize| -> Result<String, FileReadError> {
        let column = cast(batch.column(index), &DataType::Utf8)
            .map_err(|error| malformed(scan, error.to_string()))?;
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

/// The columns of the file of `scan`, with their types and whether each has a value; none
/// for an empty file or one without rows (MG-REQ-0454.5, MG-REQ-0456.2).
///
/// # Errors
///
/// Fails with [`FileReadError::Malformed`] when DuckDB cannot read the file, or a CSV file
/// without header has another number of fields than `names`.
pub fn file_columns(
    connection: &mut dyn DatabaseConnection,
    scan: FileScan<'_>,
    dialect: Option<&Dialect>,
) -> Result<Vec<FileColumn>, FileReadError> {
    let (from, params) = source(scan, dialect);
    // sql: identifiers quoted by quote_identifier; the source binds every value
    let all = format!("SELECT * FROM {from}");
    let described = connection
        .describe(&all, &params)
        .map_err(|error| read_error(scan, error))?;
    let counts: Vec<String> = described
        .iter()
        .map(|column| format!("count({})", quote_identifier(&column.name)))
        .collect();
    let counts = format!("count(*), {}", counts.join(", "));
    // sql: identifiers quoted by quote_identifier
    let sql = format!("SELECT {counts} FROM {from}");
    let batches = connection
        .query_arrow(&sql, &params)
        .map_err(|error| read_error(scan, error))?;
    let counted = counted(&batches);
    if counted.first().copied().unwrap_or(0) == 0 {
        return Ok(Vec::new());
    }
    let names = names(scan, dialect, described.iter().map(|c| c.name.clone()))?;
    Ok(names
        .into_iter()
        .zip(&described)
        .zip(counted.iter().skip(1))
        .map(|((name, column), count)| FileColumn {
            name,
            data_type: column.data_type.clone(),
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
    columns: &[ReadColumn],
    each: &mut dyn FnMut(RecordBatch) -> Result<(), PortError>,
) -> Result<(), FileReadError> {
    let (from, params) = source(scan, dialect);
    let (selected, bad) = selection(scan, dialect, columns)?;
    // sql: identifiers quoted by quote_identifier
    let sql = format!("SELECT {selected}, {bad} AS \"{BAD}\" FROM {from}");
    let mut record = 0_usize;
    let mut failure: Option<FileReadError> = None;
    let mut checked = |batch: RecordBatch| -> Result<(), PortError> {
        let index = batch.num_columns() - 1;
        let flags = cast(batch.column(index), &DataType::Utf8)
            .map_err(|error| PortError::Failed(error.to_string()))?;
        let flags = flags.as_string::<i32>();
        if let Some(row) = (0..flags.len()).find(|row| !flags.is_null(*row)) {
            let column = flags.value(row);
            let target = columns
                .iter()
                .find(|read| read.raw == column)
                .map_or("", |read| read.data_type.as_str());
            failure = Some(malformed(
                scan,
                format!(
                    "record {} has a value of column `{column}` that does not cast to {target}",
                    record + row + 1
                ),
            ));
            return Err(PortError::Failed("a value does not cast".to_owned()));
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
    result.map_err(|error| match error {
        PortError::Failed(_) | PortError::Refused(_) => read_error(scan, error),
        other => FileReadError::Port(other),
    })
}

/// The selected columns, cast and renamed, and the expression naming the first column of a
/// row whose value does not cast.
fn selection(
    scan: FileScan<'_>,
    dialect: Option<&Dialect>,
    columns: &[ReadColumn],
) -> Result<(String, String), FileReadError> {
    let mut selected = Vec::new();
    let mut bad = Vec::new();
    for column in columns {
        let field = quote_identifier(&in_file(scan, dialect, &column.name));
        let data_type = sql_type(&column.data_type).ok_or_else(|| {
            malformed(scan, format!("`{}` is not a DuckDB type", column.data_type))
        })?;
        let raw = quote_identifier(&column.raw);
        selected.push(format!("TRY_CAST({field} AS {data_type}) AS {raw}"));
        bad.push(format!(
            "WHEN {field} IS NOT NULL AND TRY_CAST({field} AS {data_type}) IS NULL THEN {}",
            sql_text(&column.raw)
        ));
    }
    if selected.is_empty() {
        return Err(malformed(scan, "the file has no column".to_owned()));
    }
    Ok((selected.join(", "), format!("CASE {} END", bad.join(" "))))
}

/// The names of the columns DuckDB `described`: the declared `names` of a CSV file without
/// header, whose number of fields must match.
fn names(
    scan: FileScan<'_>,
    dialect: Option<&Dialect>,
    described: impl Iterator<Item = String>,
) -> Result<Vec<String>, FileReadError> {
    let described: Vec<String> = described.collect();
    match (scan.csv.names.as_ref(), dialect) {
        (Some(names), Some(dialect)) if !dialect.header => {
            if names.len() != described.len() {
                return Err(malformed(
                    scan,
                    format!(
                        "its records have {} fields and `names` gives {}",
                        described.len(),
                        names.len()
                    ),
                ));
            }
            Ok(names.clone())
        }
        _ => Ok(described),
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
fn read_error(scan: FileScan<'_>, error: PortError) -> FileReadError {
    let message = match &error {
        PortError::Failed(message) | PortError::Refused(message) => message.clone(),
        _ => return FileReadError::Port(error),
    };
    if scan.format == FileFormat::Parquet && message.to_lowercase().contains("encrypt") {
        return FileReadError::Encrypted {
            file: scan.relative.to_owned(),
        };
    }
    malformed(scan, message)
}

/// A malformed file.
fn malformed(scan: FileScan<'_>, message: String) -> FileReadError {
    FileReadError::Malformed {
        file: scan.relative.to_owned(),
        message,
    }
}
