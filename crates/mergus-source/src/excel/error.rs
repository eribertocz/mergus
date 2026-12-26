//! Why a workbook, or a table of files, cannot be read, each with what to do.

use super::cell::Cells;

/// Why a workbook cannot be read (`MG-0421` to `MG-0428`).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ExcelError {
    /// The file has a password (`MG-0421`, MG-REQ-0461.1).
    #[error(
        "the workbook `{file}` has a password; open it in Excel, remove the password and save it"
    )]
    Password {
        /// The file, relative to the location.
        file: String,
    },
    /// The file is not a workbook (`MG-0421`, MG-REQ-0461.1).
    #[error(
        "the file `{file}` is not an Excel workbook: it holds {holds}; save it from Excel as \
         `.xlsx`, or leave it out of `path`"
    )]
    NotAWorkbook {
        /// The file, relative to the location.
        file: String,
        /// What its content is.
        holds: &'static str,
    },
    /// Cells hold an error, or a formula without a stored value (`MG-0422`, MG-REQ-0461.5,
    /// MG-REQ-0461.6).
    #[error("{} no value: {cells}; {fix}", holds(cells.count, "holds", "hold"))]
    NoValue {
        /// The cells.
        cells: Cells,
        /// What to do.
        fix: &'static str,
    },
    /// Cells do not fit the type of their column (`MG-0423`, MG-REQ-0461.4).
    #[error("{} not fit the type of the column: {cells}; no row of the file was loaded",
        holds(cells.count, "does", "do"))]
    Unfit {
        /// The cells.
        cells: Cells,
    },
    /// Several sheets hold a table and `sheet` is not set (`MG-0424`, MG-REQ-0462.1).
    #[error(
        "several sheets of `{file}` hold a table; choose with one of these lines: {}",
        lines(sheets)
    )]
    SeveralSheets {
        /// The file, relative to the location.
        file: String,
        /// The sheets.
        sheets: Vec<String>,
    },
    /// A sheet named without a glob is not in the file (`MG-0425`, MG-REQ-0462.3).
    #[error("`{file}` has no sheet `{sheet}`; it has {}", quoted(sheets))]
    MissingSheet {
        /// The file, relative to the location.
        file: String,
        /// The sheet of `sheet`.
        sheet: String,
        /// The sheets it has.
        sheets: Vec<String>,
    },
    /// No row is the header of the sheet (`MG-0426`, MG-REQ-0463.2).
    #[error(
        "no row of sheet `{sheet}` of `{file}` is the header of a table; set `header_row` or \
         `range`. Its first rows:{}", rows.iter().map(|row| format!("\n  {row}")).collect::<String>()
    )]
    NoHeader {
        /// The file, relative to the location.
        file: String,
        /// The sheet.
        sheet: String,
        /// Its first ten rows, each with its number.
        rows: Vec<String>,
    },
    /// A column of `required` is not in the sheet (`MG-0427`, MG-REQ-0463.5).
    #[error(
        "sheet `{sheet}` of `{file}` has no column `{column}`, which `required` names; it \
        has {}",
        quoted(columns)
    )]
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
    #[error(
        "`{file}` shares no column with its table, which has {}; it has {}. Move it out of \
         `path`, or give it a table of its own",
        quoted(table),
        quoted(columns)
    )]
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

/// `count` cells and the verb in its number.
fn holds(count: u64, one: &str, many: &str) -> String {
    match count {
        1 => format!("1 cell {one}"),
        count => format!("{count} cells {many}"),
    }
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
