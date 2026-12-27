//! The rows of a sheet, one at a time, with the text of each merged range in each of its cells
//! (MG-REQ-0461.8).

use mergus_contracts::text;
use std::collections::BTreeMap;
use std::ops::ControlFlow;

use super::cell::Value;
use super::workbook::{Merged, Workbook, malformed};
use crate::file_read::FileReadError;

/// One cell of a row.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct RowCell {
    /// Its column, from 0.
    pub(super) column: u32,
    /// Its value.
    pub(super) value: Value,
    /// Whether the value is that of a merged range that starts in a row above.
    pub(super) from_above: bool,
    /// Whether it is the first cell of a merged range that gives its value to no other cell,
    /// as it is not text.
    pub(super) alone: bool,
}

/// What each row goes to: its number, from 0, and its cells that hold something, in order. An
/// empty row is not given.
pub(super) type EachRow<'a> =
    &'a mut dyn FnMut(u32, &[RowCell]) -> Result<ControlFlow<()>, FileReadError>;

/// The rows of a sheet as its cells arrive.
struct Rows<'a> {
    /// The merged ranges that start at or after the current row.
    merged: &'a [Merged],
    /// The merged texts that later rows repeat, by their first column, with their last column
    /// and last row.
    open: BTreeMap<u32, (u32, u32, String)>,
    /// The next row to give.
    next: u32,
    /// The current row.
    cells: Vec<RowCell>,
}

impl Rows<'_> {
    /// The cell at `column` of the current row, when it holds something.
    fn at(&self, column: u32) -> std::result::Result<usize, usize> {
        self.cells.binary_search_by_key(&column, |cell| cell.column)
    }

    /// Gives the text of a merged range to the empty cells of the current row from `first` to
    /// `last`.
    fn fill(&mut self, (first, last): (u32, u32), text: &str, from_above: bool) {
        for column in first..=last {
            if let Err(place) = self.at(column) {
                let cell = RowCell {
                    column,
                    value: Value::Text(text.to_owned()),
                    from_above,
                    alone: false,
                };
                self.cells.insert(place, cell);
            }
        }
    }

    /// Ends the row `self.next` and gives it to `each`.
    fn end(&mut self, each: EachRow<'_>) -> Result<ControlFlow<()>, FileReadError> {
        let row = self.next;
        self.open.retain(|_, (_, last, _)| *last >= row);
        for (first, (last, _, text)) in &self.open.clone() {
            self.fill((*first, *last), text, true);
        }
        while let Some((merged, rest)) = self.merged.split_first() {
            if merged.start.0 > row {
                break;
            }
            self.merged = rest;
            let (Ok(place), true) = (self.at(merged.start.1), merged.start.0 == row) else {
                continue;
            };
            let Value::Text(text) = &self.cells[place].value else {
                self.cells[place].alone = true;
                continue;
            };
            let text = text.clone();
            self.fill((merged.start.1, merged.end.1), &text, false);
            if merged.end.0 > row {
                self.open
                    .insert(merged.start.1, (merged.end.1, merged.end.0, text));
            }
        }
        self.next += 1;
        if self.cells.is_empty() {
            return Ok(ControlFlow::Continue(()));
        }
        let flow = each(row, &self.cells);
        self.cells.clear();
        flow
    }

    /// Ends the rows before `row`; those with nothing are passed over at once.
    fn reach(&mut self, row: u32, each: EachRow<'_>) -> Result<ControlFlow<()>, FileReadError> {
        while self.next < row {
            if self.cells.is_empty() && self.open.is_empty() {
                self.next = row;
                break;
            }
            if self.end(each)?.is_break() {
                return Ok(ControlFlow::Break(()));
            }
        }
        Ok(ControlFlow::Continue(()))
    }
}

/// Gives `each` every row of `sheet` that holds something, in order, until it breaks.
pub(super) fn rows(
    book: &mut Workbook<'_>,
    sheet: &str,
    each: EachRow<'_>,
) -> Result<(), FileReadError> {
    let merged = book.merged(sheet)?;
    let relative = book.scan.relative;
    let mut rows = Rows {
        merged: &merged,
        open: BTreeMap::new(),
        next: 0,
        cells: Vec::new(),
    };
    let mut stopped = false;
    book.cells(sheet, &mut |row, column, value| {
        if row < rows.next {
            let message = text!("source-rows-unordered", sheet);
            return Err(malformed(relative, message));
        }
        if rows.reach(row, each)?.is_break() {
            stopped = true;
            return Ok(ControlFlow::Break(()));
        }
        if value != Value::Empty {
            let cell = RowCell {
                column,
                value,
                from_above: false,
                alone: false,
            };
            match rows.at(column) {
                Ok(place) => rows.cells[place] = cell,
                Err(place) => rows.cells.insert(place, cell),
            }
        }
        Ok(ControlFlow::Continue(()))
    })?;
    // The row of the last cell, then those a merged text goes on in.
    while !stopped && !(rows.cells.is_empty() && rows.open.is_empty()) {
        stopped = rows.end(each)?.is_break();
    }
    Ok(())
}
