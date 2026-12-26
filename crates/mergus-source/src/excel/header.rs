//! Where the table of a sheet starts: the row of its header, by one fixed rule, or as
//! `header_row` or `range` say (MG-REQ-0463).

use std::collections::{BTreeMap, BTreeSet};
use std::ops::ControlFlow;

use super::ExcelOptions;
use super::cell::Value;
use super::rows::{RowCell, rows};
use super::workbook::Workbook;
use crate::file_read::FileReadError;

/// The rows the header is looked for in (MG-REQ-0463.1).
const SEARCHED: u32 = 50;

/// The rows a failure shows (MG-REQ-0463.2).
const SHOWN: usize = 10;

/// The names a table holds already, for the header of a later file (MG-REQ-0463.1).
#[derive(Clone, Copy)]
pub struct KnownNames<'a> {
    /// The names of the columns of the table that a file gives.
    pub names: &'a [String],
    /// How many of the names of a file the table holds.
    pub shared: &'a dyn Fn(&[String]) -> usize,
}

/// The cells `range` names (MG-REQ-0463.2), from 0 and included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    /// The first row, that of the header, when the range gives it.
    pub(crate) top: Option<u32>,
    /// The last row; `None` for an open range.
    pub(crate) bottom: Option<u32>,
    /// The first column.
    pub(crate) left: u32,
    /// The last column.
    pub(crate) right: u32,
}

impl Area {
    /// The area of `text`, in A1 notation, such as `B4:H` or `$B$4:$H$90`; `None` when it is
    /// none.
    #[must_use]
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let text = text.replace('$', "");
        let (first, last) = text.split_once(':')?;
        let (top, left) = super::cell::position(first)?;
        let (bottom, right) = super::cell::position(last)?;
        let upright = left <= right && bottom.is_none_or(|bottom| top.unwrap_or(0) <= bottom);
        upright.then_some(Self {
            top,
            bottom,
            left,
            right,
        })
    }

    /// Whether the column `column` is inside.
    fn spans(&self, column: u32) -> bool {
        (self.left..=self.right).contains(&column)
    }
}

/// The table of a sheet: its columns and where its rows start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Table {
    /// The first row below the header, from 0.
    pub(super) first: u32,
    /// The last row, of a closed `range`.
    pub(super) last: Option<u32>,
    /// The columns, each with its name; an empty one when the header gives none.
    pub(super) columns: Vec<(u32, String)>,
    /// How many rows above the header hold something (MG-REQ-0463.4).
    pub(super) above: usize,
    /// How many cells `range` leaves out.
    pub(super) outside: u64,
    /// Whether a row below the header holds something.
    pub(super) filled: bool,
}

impl Table {
    /// Whether the row at `row` is one of its rows.
    pub(super) fn holds(&self, row: u32) -> bool {
        row >= self.first && self.last.is_none_or(|last| row <= last)
    }
}

/// What a sheet holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Found {
    /// Nothing.
    Empty,
    /// A table.
    Table(Table),
    /// Cells, but no header: its first ten rows, as text.
    NoHeader(Vec<String>),
    /// A table with none of the names raw holds: its own names (MG-REQ-0464.5).
    Unrelated(Vec<String>),
}

/// The first rows of a sheet and what is known of the others.
#[derive(Default)]
struct Survey {
    /// The rows that hold something among those searched, and as many as a failure shows.
    window: BTreeMap<u32, Vec<RowCell>>,
    /// The columns used below the window.
    below: BTreeSet<u32>,
    /// The rows above the header that `header_row` sets.
    above: usize,
    /// The cells `range` leaves out.
    outside: u64,
}

/// Finds the table of `sheet`. `known` are the names of a table that raw has already.
pub(super) fn find(
    book: &mut Workbook<'_>,
    sheet: &str,
    options: &ExcelOptions,
    known: Option<KnownNames<'_>>,
) -> Result<Found, FileReadError> {
    let scan = book.scan;
    let area = options.range;
    let bottom = area.and_then(|area| area.bottom);
    let set = options.header_row.map(|row| row.saturating_sub(1));
    let set = set.or(area.map(|area| area.top.unwrap_or(0)));
    let mut survey = Survey::default();
    rows(book, sheet, &mut |row, cells| {
        let inside = area.is_none_or(|area| area.top.is_none_or(|top| row >= top))
            && bottom.is_none_or(|bottom| row <= bottom);
        let kept: Vec<RowCell> = cells
            .iter()
            .filter(|cell| inside && area.is_none_or(|area| area.spans(cell.column)))
            .cloned()
            .collect();
        survey.outside += (cells.len() - kept.len()) as u64;
        if kept.is_empty() {
            return Ok(ControlFlow::Continue(()));
        }
        if set.is_some_and(|set| row < set) {
            survey.above += 1;
        }
        let of_header = set.is_some_and(|set| (set..set + options.header_rows).contains(&row));
        let wanted = match set {
            Some(_) => of_header,
            None => row < SEARCHED,
        };
        if wanted || survey.window.len() < SHOWN {
            survey.window.insert(row, kept);
        } else {
            survey.below.extend(kept.iter().map(|cell| cell.column));
        }
        Ok(ControlFlow::Continue(()))
    })?;
    let shown = |value: &Value| scan.shown(value);
    Ok(survey.table((options, bottom), set, known, &shown))
}

impl Survey {
    /// The table the rows hold, whose header starts at `set` when it is given.
    fn table(
        self,
        (options, last): (&ExcelOptions, Option<u32>),
        set: Option<u32>,
        known: Option<KnownNames<'_>>,
        shown: &dyn Fn(&Value) -> Option<String>,
    ) -> Found {
        if self.window.is_empty() {
            return Found::Empty;
        }
        let height = options.header_rows;
        let start = match (set, known) {
            (Some(set), _) => Some(set),
            (None, Some(known)) if !known.names.is_empty() => {
                let start = self.first_shared(height, known);
                if start.is_none()
                    && let Some(own) = self.first_header(height)
                {
                    let names: Vec<String> = self.names(own, height).into_values().collect();
                    if (known.shared)(&names) == 0 {
                        return Found::Unrelated(names);
                    }
                }
                start
            }
            (None, _) => self.first_header(height),
        };
        let Some(start) = start else {
            return Found::NoHeader(self.shown(shown));
        };
        let first = start + height;
        let names = self.names(start, height);
        let used = self.used(first);
        let columns: BTreeSet<u32> = used.iter().chain(names.keys()).copied().collect();
        Found::Table(Table {
            first,
            last,
            columns: columns
                .into_iter()
                .map(|column| (column, names.get(&column).cloned().unwrap_or_default()))
                .collect(),
            above: match set {
                Some(_) => self.above,
                None => self.window.range(..start).count(),
            },
            outside: self.outside,
            filled: !used.is_empty(),
        })
    }

    /// The columns used in the rows from `first` on.
    fn used(&self, first: u32) -> BTreeSet<u32> {
        let near = self.window.range(first..).flat_map(|(_, cells)| cells);
        near.map(|cell| cell.column)
            .chain(self.below.iter().copied())
            .collect()
    }

    /// The names of the `height` rows from `start`, by column, joined with one space
    /// (MG-REQ-0463.3). A text merged over several of these rows is taken once.
    fn names(&self, start: u32, height: u32) -> BTreeMap<u32, String> {
        let mut names: BTreeMap<u32, String> = BTreeMap::new();
        for (row, cells) in self.window.range(start..start + height) {
            for cell in cells
                .iter()
                .filter(|cell| !cell.from_above || *row == start)
            {
                let shown = match &cell.value {
                    Value::Error(error) => error.clone(),
                    value => value.shown().unwrap_or_default(),
                };
                let name = names.entry(cell.column).or_default();
                if !name.is_empty() && !shown.is_empty() {
                    name.push(' ');
                }
                name.push_str(&shown);
            }
        }
        names
    }

    /// The rows a header of `height` rows may start at.
    fn starts(&self, height: u32) -> impl Iterator<Item = u32> + '_ {
        let last = SEARCHED.saturating_sub(height);
        self.window.range(..=last).map(|(row, _)| *row)
    }

    /// The first row whose names are at least two of those `known`, or the only one.
    fn first_shared(&self, height: u32, known: KnownNames<'_>) -> Option<u32> {
        self.starts(height).find(|start| {
            let names: Vec<String> = self.names(*start, height).into_values().collect();
            (known.shared)(&names) >= known.names.len().min(2)
        })
    }

    /// The first row whose cells are all text, at least two, without repeats, and cover every
    /// column used below; the first one that holds something in a sheet of one column.
    fn first_header(&self, height: u32) -> Option<u32> {
        if self.used(0).len() == 1 {
            return self.window.keys().next().copied();
        }
        self.starts(height).find(|start| {
            let cells = self.window.range(*start..*start + height);
            let text = cells
                .flat_map(|(_, cells)| cells)
                .all(|cell| matches!(cell.value, Value::Text(_)));
            let names = self.names(*start, height);
            let distinct: BTreeSet<&String> = names.values().collect();
            text && names.len() >= 2
                && distinct.len() == names.len()
                && self
                    .used(*start + height)
                    .iter()
                    .all(|column| names.contains_key(column))
        })
    }

    /// The first ten rows that hold something, each with its number.
    fn shown(&self, shown: &dyn Fn(&Value) -> Option<String>) -> Vec<String> {
        let rows = self.window.iter().take(SHOWN);
        rows.map(|(row, cells)| {
            let cells: Vec<String> = cells
                .iter()
                .map(|cell| shown(&cell.value).unwrap_or_else(|| "…".to_owned()))
                .collect();
            format!("{}: {}", row + 1, cells.join(" | "))
        })
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::Area;

    #[test]
    fn mg_req_0463_2_a_range_is_read_in_a1_notation() {
        let area = |top, bottom, left, right| {
            Some(Area {
                top,
                bottom,
                left,
                right,
            })
        };
        assert_eq!(Area::parse("B4:H"), area(Some(3), None, 1, 7));
        assert_eq!(Area::parse("$B$4:$H$90"), area(Some(3), Some(89), 1, 7));
        assert_eq!(Area::parse("a:c"), area(None, None, 0, 2));
        for wrong in ["", "B4", "H:B4", "B9:H4", "4:9", "B4:H:J"] {
            assert_eq!(Area::parse(wrong), None, "{wrong}");
        }
    }
}
