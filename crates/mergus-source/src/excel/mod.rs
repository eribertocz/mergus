//! Excel files, read cell by cell so that nothing is lost in silence (MG-REQ-0461 to
//! MG-REQ-0463).
//!
//! [`describe_workbook`] finds the sheets, the header and what each column holds;
//! [`read_workbook`] then gives the rows, in the types raw takes. Only `workbook` knows
//! `calamine` (MG-REQ-0186).

mod cell;
mod column;
mod describe;
mod error;
mod forms;
mod header;
mod hidden;
mod read;
mod rows;
mod sheets;
mod typed;
mod workbook;

use serde_json::{Map, Value as Json};

pub use cell::{CellRef, Cells};
pub use column::ColumnStats;
pub use describe::{ExcelField, ExcelFile, describe_workbook};
pub use error::ExcelError;
pub use forms::TextForms;
pub use header::{Area, KnownNames};
pub use read::{ExcelRead, SOURCE_SHEET, read_workbook};
pub use workbook::ExcelScan;

pub(crate) use cell::Value;
pub(crate) use typed::Column;

/// The keys of a table of Excel files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExcelOptions {
    /// `sheet`: names and globs; empty when it is not set.
    pub sheets: Vec<String>,
    /// `header_row`, as Excel shows it.
    pub header_row: Option<u32>,
    /// `range`.
    pub range: Option<Area>,
    /// `header_rows`, 1 when it is not set.
    pub header_rows: u32,
    /// `required`: the raw names of the columns a row must have.
    pub required: Vec<String>,
    /// Whether `errors = "null"`.
    pub errors_null: bool,
    /// `dates` and `decimal`.
    pub forms: TextForms,
}

impl Default for ExcelOptions {
    fn default() -> Self {
        Self {
            sheets: Vec::new(),
            header_row: None,
            range: None,
            header_rows: 1,
            required: Vec::new(),
            errors_null: false,
            forms: TextForms::default(),
        }
    }
}

impl ExcelOptions {
    /// The keys of `options`, which `mergus-project` has validated.
    pub(crate) fn of(options: &Map<String, Json>) -> Self {
        let list = |key: &str| match options.get(key) {
            Some(Json::String(one)) => vec![one.clone()],
            Some(Json::Array(all)) => all
                .iter()
                .filter_map(Json::as_str)
                .map(str::to_owned)
                .collect(),
            _ => Vec::new(),
        };
        let text = |key: &str| options.get(key).and_then(Json::as_str);
        let number = |key: &str| {
            let number = options.get(key).and_then(Json::as_u64)?;
            u32::try_from(number).ok()
        };
        Self {
            sheets: list("sheet"),
            header_row: number("header_row"),
            range: text("range").and_then(Area::parse),
            header_rows: number("header_rows").unwrap_or(1),
            required: list("required"),
            errors_null: text("errors") == Some("null"),
            forms: TextForms::of(options),
        }
    }

    /// Whether `sheet` reads the visible sheet `sheet`; without the key, no sheet is chosen by
    /// its name.
    #[must_use]
    pub fn reads(&self, sheet: &str) -> bool {
        self.sheets
            .iter()
            .any(|entry| entry == sheet || sheets::globbed(entry, sheet))
    }

    /// The options that find the table of a sheet no key was written for.
    fn found(&self) -> Self {
        Self {
            header_rows: self.header_rows,
            ..Self::default()
        }
    }
}
