//! The one place that knows `calamine` (MG-REQ-0186): a workbook opened by its content, its
//! sheets and merged ranges, and its cells as they are stored.

use mergus_contracts::{Text, text};
use std::io::{BufReader, Read};
use std::ops::ControlFlow;
use std::path::Path;

use calamine::{
    Data, DataRef, Dimensions, Reader, Sheet, SheetType, SheetVisible, Xls, XlsError, Xlsb,
    XlsbError, Xlsx, XlsxError,
};
use mergus_ports::{FileSystem, Operation, Place, PortName, SeekRead};

use super::cell::Value;
use super::error::ExcelError;
use super::hidden::{Hidden, xls_hidden, xlsb_hidden, xlsx_hidden};
use crate::file_read::FileReadError;

/// The file as the workbook reads it.
type File = BufReader<Box<dyn SeekRead>>;

/// The first bytes of a compound file: an `.xls`, or a workbook with a password.
const COMPOUND: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

/// What each cell goes to: its row and column, from 0, and its value.
pub(super) type EachCell<'a> =
    &'a mut dyn FnMut(u32, u32, Value) -> Result<ControlFlow<()>, FileReadError>;

/// A merged range of more than one cell, its corners from 0 and included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Merged {
    /// The row and column of its first cell.
    pub(super) start: (u32, u32),
    /// The row and column of its last cell.
    pub(super) end: (u32, u32),
}

/// A sheet of cells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SheetInfo {
    /// Its name.
    pub(super) name: String,
    /// Whether Excel shows it.
    pub(super) visible: bool,
    /// Its place among every sheet of the workbook, charts included.
    place: usize,
}

/// The reader of each format.
enum Book {
    Xlsx(Box<Xlsx<File>>),
    Xlsb(Box<Xlsb<File>>),
    Xls(Box<Xls<File>>),
}

/// The workbook to read.
#[derive(Clone, Copy)]
pub struct ExcelScan<'a> {
    /// The file system it is opened through.
    pub fs: &'a dyn FileSystem,
    /// Its absolute path.
    pub path: &'a Path,
    /// Its path relative to the location, which reports name.
    pub relative: &'a str,
    /// Whether a text looks personal: no report shows it.
    pub personal: &'a dyn Fn(&str) -> bool,
}

impl ExcelScan<'_> {
    /// What a report shows of `value`: nothing when it is empty or looks personal.
    pub(super) fn shown(&self, value: &Value) -> Option<String> {
        let text = match value {
            Value::Error(error) => return Some(error.clone()),
            value => value.shown()?,
        };
        (!(self.personal)(&text)).then_some(text)
    }
}

/// An open workbook. Its macros are never read (MG-REQ-0461.1).
pub(super) struct Workbook<'a> {
    /// The file it was opened from.
    pub(super) scan: ExcelScan<'a>,
    book: Book,
    /// Its sheets of cells, in their order.
    pub(super) sheets: Vec<SheetInfo>,
}

impl<'a> Workbook<'a> {
    /// Opens the workbook of `scan`, told apart by its content (MG-REQ-0461.1).
    pub(super) fn open(scan: ExcelScan<'a>) -> Result<Self, FileReadError> {
        let ExcelScan {
            fs, path, relative, ..
        } = scan;
        let not_one = |holds| not_a_workbook(relative, holds);
        let mut start = Vec::new();
        open(fs, path)?
            .take(512)
            .read_to_end(&mut start)
            .map_err(|error| unreadable(path, &error))?;
        let file = open(fs, path)?;
        let book = if start.starts_with(b"PK") {
            zipped(file, fs, path, relative)?
        } else if start.starts_with(&COMPOUND) {
            match cfb::CompoundFile::open(open(fs, path)?) {
                Ok(parts) if parts.exists("EncryptedPackage") => {
                    return Err(password(relative));
                }
                Ok(parts) if !parts.exists("Workbook") && !parts.exists("Book") => {
                    return Err(not_one(text!("source-holds-other-document")));
                }
                _ => {}
            }
            Book::Xls(Box::new(
                Xls::new(file).map_err(|error| xls_error(relative, error))?,
            ))
        } else {
            return Err(not_one(kind(&start)));
        };
        let sheets = match &book {
            Book::Xlsx(book) => sheets(book.sheets_metadata()),
            Book::Xlsb(book) => sheets(book.sheets_metadata()),
            Book::Xls(book) => sheets(book.sheets_metadata()),
        };
        Ok(Self { scan, book, sheets })
    }

    /// The merged ranges of `sheet`, in the order of their first rows.
    pub(super) fn merged(&mut self, sheet: &str) -> Result<Vec<Merged>, FileReadError> {
        let relative = self.scan.relative;
        let found: Vec<Dimensions> = match &mut self.book {
            Book::Xlsx(book) => book
                .merge_cells_by_sheet_name(sheet)
                .map_err(|error| xlsx_error(relative, error))?,
            Book::Xlsb(book) => book
                .merge_cells_by_sheet_name(sheet)
                .map_err(|error| xlsb_error(relative, error))?,
            Book::Xls(book) => book
                .merge_cells_by_sheet_name(sheet)
                .map_err(|error| xls_error(relative, error))?,
        };
        let mut merged: Vec<Merged> = found
            .into_iter()
            .map(|range| Merged {
                start: range.start,
                end: range.end,
            })
            .filter(|range| range.start != range.end)
            .collect();
        merged.sort_by_key(|range| range.start);
        Ok(merged)
    }

    /// The hidden rows and columns of `sheet`; `None` when the file does not say it where a
    /// workbook does (MG-REQ-0461.7).
    pub(super) fn hidden(&self, sheet: &str) -> Result<Option<Hidden>, FileReadError> {
        let Some(info) = self.sheets.iter().find(|info| info.name == sheet) else {
            return Ok(None);
        };
        let file = open(self.scan.fs, self.scan.path)?;
        let found = match &self.book {
            Book::Xlsx(_) => xlsx_hidden(file, info.place),
            Book::Xlsb(_) => xlsb_hidden(file, info.place),
            Book::Xls(_) => xls_hidden(file, info.place),
        };
        match found {
            Ok(hidden) => Ok(Some(hidden)),
            Err(error) if error.kind() == std::io::ErrorKind::InvalidData => Ok(None),
            Err(error) => Err(unreadable(self.scan.path, &error)),
        }
    }

    /// Gives `each` every cell of `sheet` that is stored, as the file orders them, until it
    /// breaks. Only an `.xls`, of at most 65,536 rows, is held whole (MG-REQ-0461.9).
    pub(super) fn cells(&mut self, sheet: &str, each: EachCell<'_>) -> Result<(), FileReadError> {
        let relative = self.scan.relative;
        match &mut self.book {
            Book::Xlsx(book) => {
                let since_1904 = book.has_1904_epoch();
                let failed = |error| xlsx_error(relative, error);
                let mut cells = book.worksheet_cells_reader(sheet).map_err(failed)?;
                while let Some(cell) = cells.next_cell_with_formula_metadata().map_err(failed)? {
                    let value = match (cell.value, &cell.formula) {
                        (DataRef::Empty, Some(_)) => Value::Uncomputed,
                        (value, _) => stored(value, since_1904),
                    };
                    if each(cell.pos.0, cell.pos.1, value)?.is_break() {
                        break;
                    }
                }
            }
            Book::Xlsb(book) => {
                let since_1904 = book.has_1904_epoch();
                let failed = |error| xlsb_error(relative, error);
                let mut cells = book.worksheet_cells_reader(sheet).map_err(failed)?;
                while let Some(cell) = cells.next_cell().map_err(failed)? {
                    let (row, column) = cell.get_position();
                    let value = stored(cell.get_value().clone(), since_1904);
                    if each(row, column, value)?.is_break() {
                        break;
                    }
                }
            }
            Book::Xls(book) => {
                let since_1904 = book.has_1904_epoch();
                let range = book
                    .worksheet_range(sheet)
                    .map_err(|error| xls_error(relative, error))?;
                let (top, left) = range.start().unwrap_or_default();
                for (row, column, value) in range.used_cells() {
                    let place = |offset: usize| u32::try_from(offset).unwrap_or(u32::MAX);
                    let value = held(value, since_1904);
                    if each(top + place(row), left + place(column), value)?.is_break() {
                        break;
                    }
                }
            }
        }
        Ok(())
    }
}

/// Opens the file at `path`, read-only (MG-REQ-0459).
fn open(fs: &dyn FileSystem, path: &Path) -> Result<File, FileReadError> {
    fs.open(path)
        .map(BufReader::new)
        .map_err(FileReadError::Port)
}

/// The workbook of a zip: an `.xlsb` when its parts are binary, else an `.xlsx` or `.xlsm`.
fn zipped(
    file: File,
    fs: &dyn FileSystem,
    path: &Path,
    relative: &str,
) -> Result<Book, FileReadError> {
    let parts = zip::ZipArchive::new(open(fs, path)?)
        .map_err(|error| malformed(relative, Text::verbatim(error.to_string())))?;
    let has = |part: &str| {
        parts
            .file_names()
            .flatten()
            .any(|name| name.eq_ignore_ascii_case(part))
    };
    if has("xl/workbook.bin") {
        let book = Xlsb::new(file).map_err(|error| xlsb_error(relative, error))?;
        return Ok(Book::Xlsb(Box::new(book)));
    }
    if !parts
        .file_names()
        .flatten()
        .any(|name| name.ends_with("workbook.xml"))
    {
        let holds = if has("content.xml") {
            text!("source-holds-opendocument")
        } else {
            text!("source-holds-zip")
        };
        return Err(not_a_workbook(relative, holds));
    }
    let book = Xlsx::new(file).map_err(|error| xlsx_error(relative, error))?;
    Ok(Book::Xlsx(Box::new(book)))
}

/// What the content of a file that starts with `start` is, when it is no workbook.
fn kind(start: &[u8]) -> Text {
    let text = String::from_utf8_lossy(start);
    let text = text.trim_start_matches(['\u{feff}', ' ', '\t', '\r', '\n']);
    let lower = text.to_ascii_lowercase();
    if lower.starts_with("<!doctype html") || lower.starts_with("<html") || lower.contains("<table")
    {
        text!("source-holds-web-page")
    } else if lower.starts_with('<') {
        Text::verbatim("XML")
    } else if start.contains(&0) || text.contains('\u{fffd}') {
        text!("source-holds-other-data")
    } else {
        text!("source-holds-text")
    }
}

/// The sheets of cells among `all`.
fn sheets(all: &[Sheet]) -> Vec<SheetInfo> {
    all.iter()
        .enumerate()
        .filter(|(_, sheet)| sheet.typ == SheetType::WorkSheet)
        .map(|(place, sheet)| SheetInfo {
            name: sheet.name.clone(),
            visible: sheet.visible == SheetVisible::Visible,
            place,
        })
        .collect()
}

/// A cell of an `.xlsx` or `.xlsb`.
fn stored(value: DataRef<'_>, since_1904: bool) -> Value {
    match value {
        DataRef::SharedString(text) => Value::text(text.to_owned()),
        value => held(&Data::from(value), since_1904),
    }
}

/// A cell as `calamine` holds it.
fn held(value: &Data, since_1904: bool) -> Value {
    match value {
        Data::Int(number) => Value::Number(*number as f64),
        Data::Float(number) => Value::Number(*number),
        Data::String(text) | Data::DurationIso(text) => Value::text(text.clone()),
        Data::Bool(value) => Value::Bool(*value),
        Data::DateTime(moment) => Value::serial(moment.as_f64(), moment.is_duration(), since_1904),
        Data::DateTimeIso(text) => Value::iso(text),
        Data::Error(error) => Value::Error(error.to_string()),
        Data::Empty => Value::Empty,
    }
}

fn password(relative: &str) -> FileReadError {
    let file = relative.to_owned();
    ExcelError::Password { file }.into()
}

fn not_a_workbook(relative: &str, holds: Text) -> FileReadError {
    let file = relative.to_owned();
    ExcelError::NotAWorkbook { file, holds }.into()
}

pub(super) fn malformed(relative: &str, message: Text) -> FileReadError {
    FileReadError::Malformed {
        file: relative.to_owned(),
        message,
    }
}

/// A failure to read the file at `path`, with its kind (MG-REQ-0153).
fn unreadable(path: &Path, error: &std::io::Error) -> FileReadError {
    let shown = path.display().to_string();
    FileReadError::Port(Place::new(PortName::FileSystem, Operation::Read, shown).io(error))
}

fn xlsx_error(relative: &str, error: XlsxError) -> FileReadError {
    match error {
        XlsxError::Password => password(relative),
        error => malformed(relative, Text::verbatim(error.to_string())),
    }
}

fn xlsb_error(relative: &str, error: XlsbError) -> FileReadError {
    match error {
        XlsbError::Password => password(relative),
        error => malformed(relative, Text::verbatim(error.to_string())),
    }
}

fn xls_error(relative: &str, error: XlsError) -> FileReadError {
    match error {
        XlsError::Password => password(relative),
        error => malformed(relative, Text::verbatim(error.to_string())),
    }
}
