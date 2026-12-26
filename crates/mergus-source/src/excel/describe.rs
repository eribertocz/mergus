//! What a workbook gives to its table, before it is read: its columns with what they hold, and
//! everything the report must say.

use std::ops::ControlFlow;

use super::ExcelOptions;
use super::cell::{CellRef, Cells, Value, address};
use super::column::ColumnStats;
use super::error::ExcelError;
use super::forms::TextForms;
use super::header::{KnownNames, Table};
use super::hidden::{Hidden, holds};
use super::rows::{RowCell, rows};
use super::sheets::choose;
use super::workbook::{ExcelScan, Workbook};
use crate::file_read::FileReadError;

/// What the load decided on a column of a workbook.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExcelField {
    /// Its raw name.
    pub raw: String,
    /// Whether it is read: a column `[pii]` blocks is not.
    pub read: bool,
    /// Whether a report may show what its cells hold: not when a `[pii]` decision names it.
    pub shown: bool,
}

/// A sheet to read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SheetTable {
    /// Its name.
    pub(super) name: String,
    /// Its table.
    pub(super) table: Table,
    /// The column of the workbook each column of the table is, in its order.
    pub(super) fields: Vec<usize>,
    /// The columns, from 0, that `required` names.
    required: Vec<u32>,
}

impl SheetTable {
    /// The column of the workbook, and its place in `fields`, of the sheet's column `column`.
    pub(super) fn field(&self, column: u32) -> Option<usize> {
        let columns = &self.table.columns;
        let place = columns.binary_search_by_key(&column, |(column, _)| *column);
        self.fields.get(place.ok()?).copied()
    }

    /// Whether `cells` is a row of the table, and whether `required` leaves it out.
    pub(super) fn row(&self, row: u32, cells: &[RowCell]) -> RowIs {
        if !self.table.holds(row) || cells.iter().all(|cell| self.field(cell.column).is_none()) {
            return RowIs::Outside;
        }
        let has = |column: &u32| cells.iter().any(|cell| cell.column == *column);
        if self.required.iter().all(has) {
            RowIs::Data
        } else {
            RowIs::LeftOut
        }
    }
}

/// What a row of a sheet is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RowIs {
    /// Not of the table.
    Outside,
    /// A row of the table that lacks a required column (MG-REQ-0463.5).
    LeftOut,
    /// A row to read.
    Data,
}

/// A workbook ready to be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExcelFile {
    /// The name of each column, over every sheet read, in the order they are found; those of
    /// the sheets are matched by name (MG-REQ-0462.2).
    pub names: Vec<String>,
    /// What each column holds; nothing for one that is not read.
    pub stats: Vec<ColumnStats>,
    /// What the report says of the file.
    pub notices: Vec<String>,
    /// The visible sheets with a table that `sheet` leaves out (MG-REQ-0462.5).
    pub unread: Vec<String>,
    /// How many rows it gives.
    pub rows: u64,
    /// The sheets read, in the order of the workbook.
    pub(super) sheets: Vec<SheetTable>,
}

/// Describes the workbook of `scan` for a table that raw has
/// with the names `known`, if any. `keep` is called once, with the name of every column, and
/// decides each.
///
/// # Errors
///
/// Fails with a [`FileReadError::Excel`] when the file is no workbook, a sheet or its header is
/// not found, or a cell holds an error, and with another when the file cannot be read.
pub fn describe_workbook(
    scan: ExcelScan<'_>,
    options: &ExcelOptions,
    known: Option<KnownNames<'_>>,
    keep: &mut dyn FnMut(&[String]) -> Vec<ExcelField>,
) -> Result<ExcelFile, FileReadError> {
    let mut book = Workbook::open(scan)?;
    let chosen = choose(&mut book, options, known)?;
    let mut file = ExcelFile {
        names: Vec::new(),
        stats: Vec::new(),
        notices: chosen.notices,
        unread: chosen.unread,
        rows: 0,
        sheets: Vec::new(),
    };
    for (name, table) in chosen.tables {
        let fields = matched(&mut file.names, &table);
        file.sheets.push(SheetTable {
            name,
            table,
            fields,
            required: Vec::new(),
        });
    }
    let fields = keep(&file.names);
    file.stats = vec![ColumnStats::default(); fields.len()];
    for sheet in &mut file.sheets {
        sheet.required = required(scan.relative, sheet, &fields, options)?;
        let found = sheet_cells(&mut book, sheet, &fields, options, &mut file.stats)?;
        found.check(options)?;
        file.rows += found.rows;
        file.notices.extend(found.lines(&sheet.table, options));
    }
    Ok(file)
}

/// The place in `names` of each column of `table`, matched by its name and, when the sheet
/// repeats it, by which of them it is; one that `names` lacks is added.
fn matched(names: &mut Vec<String>, table: &Table) -> Vec<usize> {
    let mut places: Vec<usize> = Vec::new();
    for (_, name) in &table.columns {
        let free = names
            .iter()
            .enumerate()
            .find(|(place, known)| *known == name && !places.contains(place));
        let place = free.map_or(names.len(), |(place, _)| place);
        if place == names.len() {
            names.push(name.clone());
        }
        places.push(place);
    }
    places
}

/// The columns of `sheet` that `required` names (MG-REQ-0463.5).
fn required(
    file: &str,
    sheet: &SheetTable,
    fields: &[ExcelField],
    options: &ExcelOptions,
) -> Result<Vec<u32>, FileReadError> {
    let columns = sheet.table.columns.iter().zip(&sheet.fields);
    let raws: Vec<(u32, &String)> = columns
        .filter_map(|((column, _), field)| Some((*column, &fields.get(*field)?.raw)))
        .collect();
    let mut found = Vec::new();
    for name in &options.required {
        let Some((column, _)) = raws.iter().find(|(_, raw)| *raw == name) else {
            return Err(ExcelError::MissingRequired {
                file: file.to_owned(),
                sheet: sheet.name.clone(),
                column: name.clone(),
                columns: raws.into_iter().map(|(_, raw)| raw.clone()).collect(),
            }
            .into());
        };
        found.push(*column);
    }
    Ok(found)
}

/// What the cells of a sheet told, besides what each column holds.
#[derive(Default)]
struct SheetCells {
    /// The file and the sheet, for the report.
    place: String,
    /// The rows read.
    rows: u64,
    /// The cells with an error.
    errors: Cells,
    /// The formulas without a stored value.
    uncomputed: Cells,
    /// The merged ranges whose value stays in their first cell.
    merged: Cells,
    /// The rows `required` leaves out, by their first cell.
    left_out: Cells,
    /// The hidden rows read.
    hidden_rows: u64,
    /// The hidden columns read; `None` when the file does not tell what is hidden.
    hidden_columns: Option<usize>,
}

/// Reads every cell of `sheet`, and adds what each column holds to `stats`.
fn sheet_cells(
    book: &mut Workbook<'_>,
    sheet: &SheetTable,
    fields: &[ExcelField],
    options: &ExcelOptions,
    stats: &mut [ColumnStats],
) -> Result<SheetCells, FileReadError> {
    let scan = book.scan;
    let file = scan.relative.to_owned();
    let hidden = book.hidden(&sheet.name)?;
    let mut found = SheetCells::new(&file, sheet, hidden.as_ref());
    let hidden = hidden.unwrap_or_default();
    let file = &file;
    rows(book, &sheet.name, &mut |row, cells| {
        let is = sheet.row(row, cells);
        let mut read = cells.iter().filter_map(|cell| {
            let place = sheet.field(cell.column)?;
            let field = fields.get(place)?;
            let shown = move || scan.shown(&cell.value).filter(|_| field.shown);
            let named = move || CellRef {
                file: file.clone(),
                sheet: sheet.name.clone(),
                cell: address(row, cell.column),
                shown: shown(),
            };
            Some((place, field, cell, named))
        });
        match is {
            RowIs::Outside => return Ok(ControlFlow::Continue(())),
            RowIs::LeftOut => {
                if let Some((.., named)) = read.next() {
                    found.left_out.add(named);
                }
                return Ok(ControlFlow::Continue(()));
            }
            RowIs::Data => {}
        }
        found.rows += 1;
        found.hidden_rows += u64::from(holds(&hidden.rows, row));
        for (place, _, cell, named) in read.filter(|(_, field, ..)| field.read) {
            found.read(cell, (&mut stats[place], &options.forms), named);
        }
        Ok(ControlFlow::Continue(()))
    })?;
    Ok(found)
}

impl SheetCells {
    /// Those of `sheet` of `file`, none read yet, with what is `hidden` when the file tells it.
    fn new(file: &str, sheet: &SheetTable, hidden: Option<&Hidden>) -> Self {
        let hides = |hidden: &Hidden| {
            let columns = sheet.table.columns.iter();
            let hides = columns.filter(|(column, _)| holds(&hidden.columns, *column));
            hides.count()
        };
        Self {
            place: format!("{file}, {}", sheet.name),
            hidden_columns: hidden.map(hides),
            ..Self::default()
        }
    }

    /// Adds `cell`, which `named` names, to these or to `stats`, what its column holds.
    fn read(
        &mut self,
        cell: &RowCell,
        (stats, forms): (&mut ColumnStats, &TextForms),
        named: impl Fn() -> CellRef,
    ) {
        match &cell.value {
            Value::Error(_) => self.errors.add(named),
            Value::Uncomputed => self.uncomputed.add(named),
            value => {
                if cell.alone {
                    self.merged.add(&named);
                }
                stats.add(value, forms, named);
            }
        }
    }

    /// Fails on a cell with an error or a formula without value (MG-REQ-0461.5,
    /// MG-REQ-0461.6).
    fn check(&self, options: &ExcelOptions) -> Result<(), ExcelError> {
        if options.errors_null {
            return Ok(());
        }
        let (cells, fix) = if self.uncomputed.count > 0 {
            (
                &self.uncomputed,
                "a formula has no stored value: open the file in Excel and save it",
            )
        } else if self.errors.count > 0 {
            (
                &self.errors,
                "correct them, or set `errors = \"null\"` to read them as NULL",
            )
        } else {
            return Ok(());
        };
        let cells = cells.clone();
        Err(ExcelError::NoValue { cells, fix })
    }

    /// The report lines of the sheet.
    fn lines(&self, table: &Table, options: &ExcelOptions) -> Vec<String> {
        let above = table.above as u64;
        let row = |count, what: &str| (count, format!("{} {what}", counted(count, "row")));
        let cells = |cells: &Cells, what: &str| {
            let count = cells.count;
            (count, format!("{} {what}: {cells}", counted(count, "cell")))
        };
        let left = &self.left_out;
        let without = format!(
            "left out, without `{}`: {left}",
            options.required.join("`, `")
        );
        let outside = counted(table.outside, "cell");
        let alone = "of a merged range read in its first cell only, as it is not text";
        let hidden = match self.hidden_columns {
            Some(columns) => (
                columns as u64,
                format!("{} read", counted(columns as u64, "hidden column")),
            ),
            None => (
                1,
                "the file does not tell which rows are hidden; all are read".to_owned(),
            ),
        };
        [
            row(above, "above the header"),
            (table.outside, format!("{outside} outside `range`")),
            row(left.count, &without),
            cells(&self.errors, "with an error read as NULL"),
            cells(
                &self.uncomputed,
                "with a formula without value read as NULL",
            ),
            cells(&self.merged, alone),
            (
                self.hidden_rows,
                format!("{} read", counted(self.hidden_rows, "hidden row")),
            ),
            hidden,
        ]
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(_, line)| format!("{}: {line}", self.place))
        .collect()
    }
}

/// `count` of `what`, in its number.
fn counted(count: u64, what: &str) -> String {
    match count {
        1 => format!("1 {what}"),
        count => format!("{count} {what}s"),
    }
}
