//! Which sheets of a workbook are read (MG-REQ-0462).

use super::ExcelOptions;
use super::error::ExcelError;
use super::header::{Found, KnownNames, Table, find};
use super::workbook::{SheetInfo, Workbook};
use crate::file_read::FileReadError;
use crate::glob::matches;
use mergus_contracts::{Text, text};

/// The sheets read, and what is said of the others.
#[derive(Debug, Default)]
pub(super) struct Chosen {
    /// Each sheet read, with its table, in the order of the workbook.
    pub(super) tables: Vec<(String, Table)>,
    /// What the report says.
    pub(super) notices: Vec<Text>,
    /// The visible sheets that hold a table and that `sheet` leaves out (MG-REQ-0462.5).
    pub(super) unread: Vec<String>,
}

/// Whether `entry` of `sheet` names a sheet of `sheets` or has no character of a glob.
fn exact(entry: &str, sheets: &[SheetInfo]) -> bool {
    sheets.iter().any(|sheet| sheet.name == entry) || !entry.contains(['*', '?', '['])
}

/// Whether the glob `glob` matches the sheet named `sheet`. The `/` that separates the segments
/// of a path is a character as any other here.
pub(super) fn globbed(glob: &str, sheet: &str) -> bool {
    matches(&glob.replace('/', "\u{0}"), &sheet.replace('/', "\u{0}"))
}

/// The sheets of `book` that `options` choose.
pub(super) fn choose(
    book: &mut Workbook<'_>,
    options: &ExcelOptions,
    known: Option<KnownNames<'_>>,
) -> Result<Chosen, FileReadError> {
    let sheets = book.sheets.clone();
    let file = book.scan.relative.to_owned();
    if options.sheets.is_empty() {
        return only(book, &sheets, options, known);
    }
    let (names, globs): (Vec<&String>, Vec<&String>) = options
        .sheets
        .iter()
        .partition(|entry| exact(entry, &sheets));
    has_every(&file, &names, &sheets)?;
    let mut chosen = Chosen::default();
    let mut matched = false;
    for sheet in sheets {
        let named = names.contains(&&sheet.name);
        let matches = sheet.visible && globs.iter().any(|glob| globbed(glob, &sheet.name));
        if !named && !matches {
            // The names raw holds do not decide what another table is.
            if sheet.visible && holds_rows(&find(book, &sheet.name, &options.found(), None)?) {
                chosen.unread.push(sheet.name);
            }
            continue;
        }
        matched = true;
        match find(book, &sheet.name, options, known)? {
            Found::Table(table) => chosen.tables.push((sheet.name, table)),
            Found::Empty if named => {}
            Found::Empty => chosen.notices.push(no_table(&file, &sheet.name)),
            Found::NoHeader(_) if !named => chosen.notices.push(no_table(&file, &sheet.name)),
            other => return Err(refused(&file, &sheet.name, other, known)),
        }
    }
    if !matched {
        let globs: Vec<String> = globs.iter().map(|glob| format!("`{glob}`")).collect();
        chosen.notices.push(text!(
            "source-no-visible-sheet",
            file,
            join = globs.join(", ")
        ));
    }
    Ok(chosen)
}

/// Fails when `file`, whose sheets are `sheets`, lacks one of `names` (MG-REQ-0462.3).
fn has_every(file: &str, names: &[&String], sheets: &[SheetInfo]) -> Result<(), ExcelError> {
    let has = |name: &String| sheets.iter().any(|sheet| sheet.name == *name);
    let Some(missing) = names.iter().find(|name| !has(name)) else {
        return Ok(());
    };
    Err(ExcelError::MissingSheet {
        file: file.to_owned(),
        sheet: (*missing).clone(),
        sheets: sheets.iter().map(|sheet| sheet.name.clone()).collect(),
    })
}

/// The only visible sheet that holds a table (MG-REQ-0462.1).
fn only(
    book: &mut Workbook<'_>,
    sheets: &[SheetInfo],
    options: &ExcelOptions,
    known: Option<KnownNames<'_>>,
) -> Result<Chosen, FileReadError> {
    let file = book.scan.relative.to_owned();
    let mut chosen = Chosen::default();
    let (mut full, mut others) = (Vec::new(), Vec::new());
    for sheet in sheets.iter().filter(|sheet| sheet.visible) {
        match find(book, &sheet.name, options, known)? {
            Found::Empty => {}
            found if holds_rows(&found) => full.push((sheet.name.clone(), found)),
            found => others.push((sheet.name.clone(), found)),
        }
    }
    if full.len() > 1 {
        let sheets = full.into_iter().map(|(name, _)| name).collect();
        return Err(ExcelError::SeveralSheets { file, sheets }.into());
    }
    if full.is_empty() {
        // Cells that are no table are never passed over in silence.
        let lost = others
            .iter()
            .position(|(_, found)| matches!(found, Found::NoHeader(_)));
        if let Some(lost) = lost {
            let (sheet, found) = others.swap_remove(lost);
            return Err(refused(&file, &sheet, found, known));
        }
    }
    for (sheet, _) in others {
        chosen.notices.push(no_table(&file, &sheet));
    }
    for (sheet, found) in full {
        match found {
            Found::Table(table) => chosen.tables.push((sheet, table)),
            other => return Err(refused(&file, &sheet, other, known)),
        }
    }
    Ok(chosen)
}

/// Whether `found` is a table with rows.
fn holds_rows(found: &Found) -> bool {
    match found {
        Found::Table(table) => table.filled,
        Found::Unrelated(_) => true,
        Found::Empty | Found::NoHeader(_) => false,
    }
}

/// The failure of a sheet that must be read and gives no table.
fn refused(file: &str, sheet: &str, found: Found, known: Option<KnownNames<'_>>) -> FileReadError {
    let (file, sheet) = (file.to_owned(), sheet.to_owned());
    match found {
        Found::Unrelated(columns) => ExcelError::NothingShared {
            file,
            columns,
            table: known.map(|known| known.names.to_vec()).unwrap_or_default(),
        },
        Found::NoHeader(rows) => ExcelError::NoHeader { file, sheet, rows },
        Found::Empty | Found::Table(_) => ExcelError::NoHeader {
            file,
            sheet,
            rows: Vec::new(),
        },
    }
    .into()
}

/// The report line of a sheet passed over (MG-REQ-0462.3).
fn no_table(file: &str, sheet: &str) -> Text {
    text!("source-sheet-without-table", file, sheet)
}
