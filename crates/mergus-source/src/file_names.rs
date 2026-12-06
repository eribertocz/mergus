//! The names of the columns of a file as the file writes them (MG-REQ-0455.1). DuckDB gives a
//! name equal but for letter case to an earlier one the name `<name>_<n>`; the names it gave
//! are kept to read the file, and the file's own names are read back to name raw columns.

use arrow::array::{Array, AsArray, RecordBatch};
use arrow::compute::cast;
use arrow::datatypes::{DataType, Int64Type};
use mergus_ports::{DatabaseConnection, SqlValue};

use crate::file_options::FileFormat;
use crate::file_read::{Dialect, FileReadError, FileScan, malformed, read_error};
use crate::file_sql::{header_source, objects_source};

/// The names of the file of `scan` as it writes them, in field order, given `described`,
/// the names DuckDB gave its columns. When DuckDB may have renamed one, the file's names are
/// read exactly: the header of a CSV file, the declared `names` of one without, the footer of
/// a Parquet file, the keys of a JSON file in the order first found.
///
/// # Errors
///
/// Fails with [`FileReadError::Malformed`] when the file's names cannot be read, or are not
/// as many as DuckDB's.
pub(crate) fn names_in_file(
    connection: &mut dyn DatabaseConnection,
    scan: FileScan<'_>,
    dialect: Option<&Dialect>,
    described: Vec<String>,
) -> Result<Vec<String>, FileReadError> {
    if !(0..described.len()).any(|index| maybe_renamed(&described, index)) {
        return Ok(described);
    }
    let read = match (scan.format, dialect) {
        (FileFormat::Csv, Some(dialect)) if dialect.header => header(connection, scan, dialect)?,
        (FileFormat::Csv, _) => scan.csv.names.clone().unwrap_or_default(),
        (FileFormat::Parquet, _) => footer(connection, scan)?,
        (FileFormat::Json, _) => keys(connection, scan)?,
    };
    if read.len() != described.len() {
        return Err(malformed(
            scan,
            format!(
                "DuckDB reads {} columns and the file names {}, so the names of its columns \
                 cannot be told",
                described.len(),
                read.len()
            ),
        ));
    }
    Ok(read)
}

/// Whether DuckDB may have renamed `names[index]`: it is `<name>_<n>` and an earlier name
/// equals `<name>` but for letter case.
fn maybe_renamed(names: &[String], index: usize) -> bool {
    let Some((base, number)) = names.get(index).and_then(|name| name.rsplit_once('_')) else {
        return false;
    };
    if number.is_empty() || !number.bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }
    let lower = base.to_lowercase();
    names
        .iter()
        .take(index)
        .any(|earlier| earlier.to_lowercase() == lower)
}

/// The first record of a CSV file with header, read as text: its names.
fn header(
    connection: &mut dyn DatabaseConnection,
    scan: FileScan<'_>,
    dialect: &Dialect,
) -> Result<Vec<String>, FileReadError> {
    let (from, params) = header_source(scan, dialect);
    // sql: identifiers quoted by quote_identifier; the source binds every value
    let sql = format!("SELECT * FROM {from} LIMIT 1");
    let batches = connection
        .query_arrow(&sql, &params)
        .map_err(|error| read_error(scan, error))?;
    let Some(batch) = batches.iter().find(|batch| batch.num_rows() > 0) else {
        return Ok(Vec::new());
    };
    let mut names = Vec::with_capacity(batch.num_columns());
    for column in batch.columns() {
        let column = cast(column, &DataType::Utf8).map_err(|error| arrow_error(scan, &error))?;
        let column = column.as_string::<i32>();
        names.push(if column.is_null(0) {
            String::new()
        } else {
            column.value(0).to_owned()
        });
    }
    Ok(names)
}

/// The keys of the records of a JSON file, each once, in the order first found.
fn keys(
    connection: &mut dyn DatabaseConnection,
    scan: FileScan<'_>,
) -> Result<Vec<String>, FileReadError> {
    let (from, params) = objects_source(scan);
    // sql: identifiers quoted by quote_identifier; the source binds every value
    let sql = format!("SELECT json_keys(json) AS names FROM {from}");
    let batches = connection
        .query_arrow(&sql, &params)
        .map_err(|error| read_error(scan, error))?;
    let mut names: Vec<String> = Vec::new();
    for batch in &batches {
        let lists = cast(batch.column(0), &DataType::new_list(DataType::Utf8, true))
            .map_err(|error| arrow_error(scan, &error))?;
        let lists = lists.as_list::<i32>();
        for row in (0..lists.len()).filter(|row| !lists.is_null(*row)) {
            let keys = lists.value(row);
            let keys = keys.as_string::<i32>();
            for key in keys.iter().flatten() {
                if !names.iter().any(|name| name == key) {
                    names.push(key.to_owned());
                }
            }
        }
    }
    Ok(names)
}

/// The top-level names of the schema in the footer of a Parquet file.
fn footer(
    connection: &mut dyn DatabaseConnection,
    scan: FileScan<'_>,
) -> Result<Vec<String>, FileReadError> {
    let path = SqlValue::Text(scan.path.to_string_lossy().into_owned());
    let batches = connection
        .query_arrow(
            "SELECT name, coalesce(num_children, 0) AS children FROM parquet_schema(?)",
            &[path],
        )
        .map_err(|error| read_error(scan, error))?;
    let mut rows: Vec<(String, i64)> = Vec::new();
    for batch in &batches {
        rows.extend(schema_rows(batch).map_err(|error| arrow_error(scan, &error))?);
    }
    let mut names = Vec::new();
    let Some((_, top)) = rows.first() else {
        return Ok(names);
    };
    let mut at = 1;
    for _ in 0..*top {
        let Some((name, _)) = rows.get(at) else {
            break;
        };
        names.push(name.clone());
        at = past(&rows, at);
    }
    Ok(names)
}

/// The index after the element at `at` of a flattened Parquet schema and its descendants.
fn past(rows: &[(String, i64)], at: usize) -> usize {
    let children = rows.get(at).map_or(0, |(_, children)| *children);
    let mut next = at + 1;
    for _ in 0..children {
        next = past(rows, next);
    }
    next
}

/// The names and child counts of `batch` of `parquet_schema`.
fn schema_rows(batch: &RecordBatch) -> Result<Vec<(String, i64)>, arrow::error::ArrowError> {
    let names = cast(batch.column(0), &DataType::Utf8)?;
    let names = names.as_string::<i32>();
    let children = cast(batch.column(1), &DataType::Int64)?;
    let children = children.as_primitive::<Int64Type>();
    Ok((0..batch.num_rows())
        .map(|row| (names.value(row).to_owned(), children.value(row)))
        .collect())
}

/// An Arrow failure on the names of the file of `scan`.
fn arrow_error(scan: FileScan<'_>, error: &arrow::error::ArrowError) -> FileReadError {
    malformed(scan, error.to_string())
}
