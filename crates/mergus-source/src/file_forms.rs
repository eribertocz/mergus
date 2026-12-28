//! The numbers and dates of a CSV file in the forms of `decimal` and `dates` (MG-REQ-0461.4).
//! DuckDB gives the text of the file, and the same code as for a workbook reads it, so that the
//! two keys mean the same with both.

use mergus_contracts::{Text, text};
use std::sync::Arc;

use arrow::array::{ArrayRef, AsArray, RecordBatch, StringArray};
use arrow::datatypes::{DataType, Field, Schema};
use arrow::error::ArrowError;
use mergus_ports::{DatabaseConnection, PortError, message};

use crate::excel::{CellRef, Cells, Column, ColumnStats, ExcelError, TextForms, Value};
use crate::file_read::{
    Dialect, FileColumn, FileReadError, FileScan, ReadColumn, malformed, read_file,
};

/// Whether the keys of `forms` say how a column that DuckDB reads as `data_type` is read.
#[must_use]
pub fn in_forms(forms: &TextForms, data_type: &str) -> bool {
    let numbers = forms.decimal.is_some() && ["BIGINT", "DOUBLE"].contains(&data_type);
    let dates = forms.dates.is_some() && ["DATE", "TIMESTAMP"].contains(&data_type);
    numbers || dates || (data_type == "VARCHAR" && !forms.is_empty())
}

/// The value of the text `text` of a CSV file: a date written `YYYY-MM-DD` is one in any form.
fn value(forms: &TextForms, text: &str) -> Value {
    match Value::iso(text) {
        date @ (Value::Day(_) | Value::Instant(_)) if forms.dates.is_some() => date,
        _ => Value::text(text.to_owned()),
    }
}

/// What each of `columns` holds, read as text from the CSV file of `scan`; `fields` are every
/// column of the file. A cell whose text `personal` tells is not shown.
///
/// # Errors
///
/// Fails as [`read_file`] does.
pub fn form_stats(
    connection: &mut dyn DatabaseConnection,
    scan: FileScan<'_>,
    dialect: Option<&Dialect>,
    (fields, columns): (&[FileColumn], &[FileColumn]),
    personal: &dyn Fn(&str) -> bool,
) -> Result<Vec<ColumnStats>, FileReadError> {
    let mut stats = vec![ColumnStats::default(); columns.len()];
    let reads: Vec<ReadColumn> = columns
        .iter()
        .map(|column| ReadColumn {
            name: column.name.clone(),
            file_type: "VARCHAR".to_owned(),
            raw: column.name.clone(),
            data_type: "VARCHAR".to_owned(),
        })
        .collect();
    let mut record = 0;
    let mut each = |batch: RecordBatch| -> Result<(), PortError> {
        for ((stats, read), array) in stats.iter_mut().zip(&reads).zip(batch.columns()) {
            for (row, text) in texts(array)?.iter().enumerate() {
                let Some(text) = text else { continue };
                let named = || csv_cell(scan, (record + row + 1, &read.raw), text, personal);
                stats.add(&value(&scan.csv.forms, text), &scan.csv.forms, named);
            }
        }
        record += batch.num_rows();
        Ok(())
    };
    if !reads.is_empty() {
        read_file(connection, scan, dialect, (fields, &reads), &mut each)?;
    }
    Ok(stats)
}

/// The texts of `array`, which DuckDB read as `VARCHAR`.
fn texts(array: &ArrayRef) -> Result<&StringArray, PortError> {
    array
        .as_string_opt::<i32>()
        .ok_or_else(|| PortError::Failed(message!("source-not-read-as-text")))
}

/// The cell of a report for the column `column` of the record `record` of a CSV file.
fn csv_cell(
    scan: FileScan<'_>,
    (record, column): (usize, &str),
    text: &str,
    personal: &dyn Fn(&str) -> bool,
) -> CellRef {
    CellRef {
        file: scan.relative.to_owned(),
        sheet: String::new(),
        cell: text!("source-record-cell", record, column),
        shown: (!personal(text)).then(|| text.to_owned()),
    }
}

/// A column of a CSV file that is read in the forms of its table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormedColumn {
    /// Its raw name.
    pub raw: String,
    /// The type of raw.
    pub data_type: DataType,
    /// Whether a failure may show what its cells hold.
    pub shown: bool,
}

/// `batch`, the rows of the CSV file of `scan` after the first `before`, with each of `columns`,
/// read as text, in its type.
///
/// # Errors
///
/// Fails with [`ExcelError::Unfit`], which names the cells, when a value does not fit its
/// column, and with [`FileReadError::Malformed`] when a type cannot be cast to.
pub fn formed_batch(
    scan: FileScan<'_>,
    before: usize,
    batch: &RecordBatch,
    columns: &[FormedColumn],
    personal: &dyn Fn(&str) -> bool,
) -> Result<RecordBatch, FileReadError> {
    let failed = |error: ArrowError| malformed(scan, Text::verbatim(error.to_string()));
    let (mut fields, mut arrays) = (Vec::new(), Vec::new());
    let mut unfit = Cells::default();
    for (field, array) in batch.schema().fields().iter().zip(batch.columns()) {
        let column = columns.iter().find(|column| column.raw == *field.name());
        let Some(column) = column.filter(|column| column.data_type != DataType::Utf8) else {
            fields.push(field.clone());
            arrays.push(array.clone());
            continue;
        };
        let text = texts(array).map_err(FileReadError::Port)?;
        let (array, rows) = typed(text, &column.data_type, &scan.csv.forms).map_err(failed)?;
        for row in rows {
            unfit.add(|| {
                let at = (before + row + 1, column.raw.as_str());
                let mut cell = csv_cell(scan, at, text.value(row), personal);
                cell.shown = cell.shown.filter(|_| column.shown);
                cell
            });
        }
        fields.push(Arc::new(Field::new(
            &column.raw,
            array.data_type().clone(),
            true,
        )));
        arrays.push(array);
    }
    if unfit.count > 0 {
        return Err(ExcelError::Unfit { cells: unfit }.into());
    }
    RecordBatch::try_new(Arc::new(Schema::new(fields)), arrays).map_err(failed)
}

/// The array of `texts` as `data_type`, read in `forms`, and the rows whose text does not fit.
fn typed(
    texts: &StringArray,
    data_type: &DataType,
    forms: &TextForms,
) -> Result<(ArrayRef, Vec<usize>), ArrowError> {
    let mut column = Column::new(data_type);
    let mut unfit = Vec::new();
    for (row, text) in texts.iter().enumerate() {
        let value = text.map_or(Value::Empty, |text| value(forms, text));
        if !column.push(&value, forms) {
            unfit.push(row);
        }
    }
    let (array, uncast) = column.finish()?;
    unfit.extend(uncast);
    unfit.sort_unstable();
    Ok((array, unfit))
}
