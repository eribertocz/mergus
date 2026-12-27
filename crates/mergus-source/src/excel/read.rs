//! The rows of a workbook, in the types raw takes.

use mergus_contracts::Text;
use std::ops::ControlFlow;
use std::sync::Arc;

use arrow::array::{ArrayRef, Int64Array, RecordBatch, StringArray};
use arrow::datatypes::{DataType, Field, Schema};
use arrow::error::ArrowError;
use mergus_ports::PortError;

use super::ExcelOptions;
use super::cell::{CellRef, Cells, Value, address};
use super::describe::{ExcelFile, RowIs, SheetTable};
use super::error::ExcelError;
use super::rows::{RowCell, rows};
use super::typed::Column;
use super::workbook::{ExcelScan, Workbook, malformed};
use crate::file_read::FileReadError;

/// The column of raw that holds the sheet of each row (MG-REQ-0462.2).
pub const SOURCE_SHEET: &str = "_source_sheet";

/// The column of raw that holds the number of each row, as Excel shows it.
const SOURCE_ROW: &str = "_source_row";

/// The rows of a batch.
const BATCH: usize = 8_192;

/// A column to read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExcelRead {
    /// Its raw name.
    pub raw: String,
    /// Its place among the names of the [`ExcelFile`].
    pub field: usize,
    /// The type of raw.
    pub data_type: DataType,
    /// Whether a failure may show what its cells hold.
    pub shown: bool,
}

/// The rows read and not yet given.
struct Batch<'a> {
    scan: ExcelScan<'a>,
    reads: &'a [ExcelRead],
    options: &'a ExcelOptions,
    columns: Vec<Column>,
    /// The number of each row, from 0, and its cells: where each value of a column is.
    numbers: Vec<u32>,
    /// The cells that do not fit.
    unfit: Cells,
}

/// Gives `each` the rows of the workbook of `scan` that [`describe_workbook`]
/// described, in batches: the columns `reads`, then `_source_sheet` and `_source_row`.
///
/// [`describe_workbook`]: super::describe_workbook
///
/// # Errors
///
/// Fails with [`ExcelError::Unfit`], which names the cells, when a value does not fit its
/// column, and as [`describe_workbook`] when the file cannot be read.
pub fn read_workbook(
    scan: ExcelScan<'_>,
    options: &ExcelOptions,
    (described, reads): (&ExcelFile, &[ExcelRead]),
    each: &mut dyn FnMut(RecordBatch) -> Result<(), PortError>,
) -> Result<(), FileReadError> {
    let mut book = Workbook::open(scan)?;
    let mut batch = Batch {
        scan,
        reads,
        options,
        columns: Vec::new(),
        numbers: Vec::new(),
        unfit: Cells::default(),
    };
    for sheet in &described.sheets {
        let places = batch.places(sheet);
        batch.start();
        rows(&mut book, &sheet.name, &mut |row, cells| {
            if sheet.row(row, cells) == RowIs::Data {
                batch.add(sheet, &places, (row, cells));
                if batch.numbers.len() >= BATCH {
                    batch.give(sheet, &places, each)?;
                }
            }
            Ok(ControlFlow::Continue(()))
        })?;
        batch.give(sheet, &places, each)?;
    }
    if batch.unfit.count > 0 {
        let cells = batch.unfit;
        return Err(ExcelError::Unfit { cells }.into());
    }
    Ok(())
}

impl Batch<'_> {
    /// The column of `sheet` that each column to read is; `None` when the sheet lacks it.
    fn places(&self, sheet: &SheetTable) -> Vec<Option<u32>> {
        let place = |read: &ExcelRead| {
            let place = sheet.fields.iter().position(|field| *field == read.field)?;
            sheet.table.columns.get(place).map(|(column, _)| *column)
        };
        self.reads.iter().map(place).collect()
    }

    /// Empties the batch.
    fn start(&mut self) {
        self.numbers.clear();
        self.columns = self
            .reads
            .iter()
            .map(|read| Column::new(&read.data_type))
            .collect();
    }

    /// Adds the row `row` of `sheet`.
    fn add(&mut self, sheet: &SheetTable, places: &[Option<u32>], (row, cells): (u32, &[RowCell])) {
        self.numbers.push(row);
        for (index, place) in places.iter().enumerate() {
            let cell = place.and_then(|column| {
                let place = cells.binary_search_by_key(&column, |cell| cell.column);
                cells.get(place.ok()?)
            });
            let value = cell.map_or(&Value::Empty, |cell| &cell.value);
            if !self.columns[index].push(value, &self.options.forms) {
                self.misfit(sheet, (index, *place), row, self.scan.shown(value));
            }
        }
    }

    /// Counts the cell at `row` of the column to read `index`, which does not fit.
    fn misfit(
        &mut self,
        sheet: &SheetTable,
        (index, column): (usize, Option<u32>),
        row: u32,
        value: Option<String>,
    ) {
        let shown = self.reads[index].shown;
        self.unfit.add(|| CellRef {
            file: self.scan.relative.to_owned(),
            sheet: sheet.name.clone(),
            cell: Text::verbatim(address(row, column.unwrap_or_default())),
            shown: value.filter(|_| shown),
        });
    }

    /// Gives the rows to `each`, unless some value did not fit, and starts again.
    fn give(
        &mut self,
        sheet: &SheetTable,
        places: &[Option<u32>],
        each: &mut dyn FnMut(RecordBatch) -> Result<(), PortError>,
    ) -> Result<(), FileReadError> {
        let failed =
            |error: ArrowError| malformed(self.scan.relative, Text::verbatim(error.to_string()));
        let numbers = std::mem::take(&mut self.numbers);
        let (mut fields, mut arrays) = (Vec::new(), Vec::<ArrayRef>::new());
        let mut uncast = Vec::new();
        for (index, column) in std::mem::take(&mut self.columns).into_iter().enumerate() {
            let (array, unfit) = column.finish().map_err(failed)?;
            let read = &self.reads[index];
            fields.push(Field::new(&read.raw, array.data_type().clone(), true));
            arrays.push(array);
            uncast.extend(unfit.into_iter().map(|row| (index, row)));
        }
        for (index, row) in uncast {
            let row = numbers.get(row).copied().unwrap_or_default();
            self.misfit(sheet, (index, places[index]), row, None);
        }
        self.start();
        if self.unfit.count > 0 || numbers.is_empty() {
            return Ok(());
        }
        fields.push(Field::new(SOURCE_SHEET, DataType::Utf8, false));
        arrays.push(Arc::new(StringArray::from(vec![
            sheet.name.as_str();
            numbers.len()
        ])));
        fields.push(Field::new(SOURCE_ROW, DataType::Int64, false));
        let numbers = numbers.into_iter().map(|row| i64::from(row) + 1);
        arrays.push(Arc::new(Int64Array::from_iter_values(numbers)));
        let batch = RecordBatch::try_new(Arc::new(Schema::new(fields)), arrays)
            .map_err(|error| malformed(self.scan.relative, Text::verbatim(error.to_string())))?;
        each(batch).map_err(FileReadError::Port)
    }
}
