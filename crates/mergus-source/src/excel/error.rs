//! Why a workbook, or a table of files, cannot be read, each with what to do.

use super::cell::Cells;
use mergus_contracts::{Text, Told, displayed, text};

/// Why a workbook cannot be read (`MG-0421` to `MG-0428`).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ExcelError {
    /// The file has a password (`MG-0421`, MG-REQ-0461.1).
    Password {
        /// The file, relative to the location.
        file: String,
    },
    /// The file is not a workbook (`MG-0421`, MG-REQ-0461.1).
    NotAWorkbook {
        /// The file, relative to the location.
        file: String,
        /// What its content is.
        holds: Text,
    },
    /// Cells hold an error, or a formula without a stored value (`MG-0422`, MG-REQ-0461.5,
    /// MG-REQ-0461.6).
    NoValue {
        /// The cells.
        cells: Cells,
        /// What to do.
        fix: Text,
    },
    /// Cells do not fit the type of their column (`MG-0423`, MG-REQ-0461.4).
    Unfit {
        /// The cells.
        cells: Cells,
    },
    /// Several sheets hold a table and `sheet` is not set (`MG-0424`, MG-REQ-0462.1).
    SeveralSheets {
        /// The file, relative to the location.
        file: String,
        /// The sheets.
        sheets: Vec<String>,
    },
    /// A sheet named without a glob is not in the file (`MG-0425`, MG-REQ-0462.3).
    MissingSheet {
        /// The file, relative to the location.
        file: String,
        /// The sheet of `sheet`.
        sheet: String,
        /// The sheets it has.
        sheets: Vec<String>,
    },
    /// No row is the header of the sheet (`MG-0426`, MG-REQ-0463.2).
    NoHeader {
        /// The file, relative to the location.
        file: String,
        /// The sheet.
        sheet: String,
        /// Its first ten rows, each with its number.
        rows: Vec<String>,
    },
    /// A column of `required` is not in the sheet (`MG-0427`, MG-REQ-0463.5).
    MissingRequired {
        /// The file, relative to the location.
        file: String,
        /// The sheet.
        sheet: String,
        /// The column of `required`.
        column: String,
        /// The columns of the sheet.
        columns: Vec<String>,
    },
    /// A file shares no column with its table (`MG-0428`, MG-REQ-0464.5).
    NothingShared {
        /// The file, relative to the location.
        file: String,
        /// The columns of the file.
        columns: Vec<String>,
        /// The columns of the table.
        table: Vec<String>,
    },
}

impl ExcelError {
    /// Returns the `MG-####` code of the error (MG-REQ-0008).
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Password { .. } | Self::NotAWorkbook { .. } => "MG-0421",
            Self::NoValue { .. } => "MG-0422",
            Self::Unfit { .. } => "MG-0423",
            Self::SeveralSheets { .. } => "MG-0424",
            Self::MissingSheet { .. } => "MG-0425",
            Self::NoHeader { .. } => "MG-0426",
            Self::MissingRequired { .. } => "MG-0427",
            Self::NothingShared { .. } => "MG-0428",
        }
    }
}

impl Told for ExcelError {
    fn text(&self) -> Text {
        match self {
            Self::Password { file } => text!("source-password", file),
            Self::NotAWorkbook { file, holds } => text!("source-not-a-workbook", file, holds),
            Self::NoValue { cells, fix } => {
                text!("source-no-value", count = cells.count, cells, fix)
            }
            Self::Unfit { cells } => {
                text!("source-unfit", count = cells.count, cells)
            }
            Self::SeveralSheets { file, sheets } => {
                text!("source-several-sheets", file, sheets = lines(sheets))
            }
            Self::MissingSheet {
                file,
                sheet,
                sheets,
            } => text!("source-missing-sheet", file, sheet, sheets = quoted(sheets)),
            Self::NoHeader { file, sheet, rows } => {
                text!("source-no-header", sheet, file, rows = lines_of(rows))
            }
            Self::MissingRequired {
                file,
                sheet,
                column,
                columns,
            } => text!(
                "source-missing-required",
                sheet,
                file,
                column,
                columns = quoted(columns)
            ),
            Self::NothingShared {
                file,
                columns,
                table,
            } => text!(
                "source-nothing-shared",
                file,
                table = quoted(table),
                columns = quoted(columns)
            ),
        }
    }
}

displayed!(ExcelError);

/// `rows`, each on a line of its own after the message.
fn lines_of(rows: &[String]) -> String {
    rows.iter().map(|row| format!("\n  {row}")).collect()
}

/// `names`, each in backquotes.
fn quoted(names: &[String]) -> String {
    let names: Vec<String> = names.iter().map(|name| format!("`{name}`")).collect();
    names.join(", ")
}

/// The line of `sheet` that reads each of `sheets` (MG-REQ-0462.1).
fn lines(sheets: &[String]) -> String {
    let lines: Vec<String> = sheets
        .iter()
        // A TOML basic string escapes what a JSON string does.
        .map(|sheet| format!("`sheet = {}`", serde_json::Value::from(sheet.as_str())))
        .collect();
    lines.join(", ")
}
