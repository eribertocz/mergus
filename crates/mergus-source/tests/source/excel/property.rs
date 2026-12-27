//! For any workbook, the cells read and those reported are the cells of the file
//! (MG-REQ-0461).

#![cfg(test)]

use mergus_contracts::Text;
use std::fmt::Write as _;
use std::io::{Cursor, Write as _};
use std::path::PathBuf;

use arrow::array::Array;
use mergus_ports::FileSystem;
use mergus_ports::real::RealFileSystem;
use mergus_source::ExcelOptions;
use proptest::prelude::*;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use super::read_at;

/// A generated cell.
#[derive(Clone, Debug)]
enum Cell {
    Empty,
    Number(f64),
    Text(String),
    Bool(bool),
    Error,
    /// A formula without value.
    Formula,
}

impl Cell {
    /// The XML of the cell at `at`.
    fn xml(&self, at: &str) -> String {
        match self {
            Self::Empty => format!("<c r=\"{at}\"/>"),
            Self::Number(number) => format!("<c r=\"{at}\"><v>{number}</v></c>"),
            Self::Text(text) => {
                format!("<c r=\"{at}\" t=\"inlineStr\"><is><t>{text}</t></is></c>")
            }
            Self::Bool(value) => format!("<c r=\"{at}\" t=\"b\"><v>{}</v></c>", u8::from(*value)),
            Self::Error => format!("<c r=\"{at}\" t=\"e\"><v>#N/A</v></c>"),
            Self::Formula => format!("<c r=\"{at}\"><f>A1+1</f></c>"),
        }
    }
}

fn cell() -> impl Strategy<Value = Cell> {
    prop_oneof![
        2 => Just(Cell::Empty),
        3 => (-1_000_000..1_000_000_i32).prop_map(|n| Cell::Number(f64::from(n) / 4.0)),
        3 => "[a-z0-9][a-z0-9 ,./-]{0,8}".prop_map(Cell::Text),
        1 => any::<bool>().prop_map(Cell::Bool),
        1 => Just(Cell::Error),
        1 => Just(Cell::Formula),
    ]
}

/// Rows of four cells; one time in twenty, all of them empty.
fn rows() -> impl Strategy<Value = Vec<Vec<Cell>>> {
    prop_oneof![
        19 => prop::collection::vec(prop::collection::vec(cell(), 4), 1..30),
        1 => (1..30_usize).prop_map(|height| vec![vec![Cell::Empty; 4]; height]),
    ]
}

/// The bytes of a workbook with one sheet: `above` titles, a header of four columns and `rows`.
fn xlsx(above: usize, rows: &[Vec<Cell>]) -> Vec<u8> {
    let mut sheet = String::new();
    let mut row = |cells: &[Cell]| {
        static ROWS: &str = "ABCD";
        let number = sheet.matches("<row").count() + 1;
        write!(sheet, "<row r=\"{number}\">").unwrap();
        for (column, cell) in ROWS.chars().zip(cells) {
            sheet.push_str(&cell.xml(&format!("{column}{number}")));
        }
        sheet.push_str("</row>");
    };
    for _ in 0..above {
        row(&[Cell::Text("a title".to_owned())]);
    }
    row(&["One", "Two", "Three", "Four"].map(|name| Cell::Text(name.to_owned())));
    rows.iter().for_each(|cells| row(cells));
    package(&sheet)
}

/// The bytes of a workbook whose one sheet has the rows `sheet`, as XML.
pub(super) fn package(sheet: &str) -> Vec<u8> {
    package_with(sheet, "")
}

/// The same, with the attributes `more` in the tag that names the sheet.
pub(super) fn package_with(sheet: &str, more: &str) -> Vec<u8> {
    let main = "xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"";
    let office = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let package = "http://schemas.openxmlformats.org/package/2006/relationships";
    let parts = [
        (
            "_rels/.rels",
            format!(
                "<Relationships xmlns=\"{package}\"><Relationship Id=\"r1\" \
                 Type=\"{office}/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>"
            ),
        ),
        (
            "xl/workbook.xml",
            format!(
                "<workbook {main} xmlns:r=\"{office}\"><sheets><sheet name=\"S\"{more} sheetId=\"1\" \
                 r:id=\"r1\"/></sheets></workbook>"
            ),
        ),
        (
            "xl/_rels/workbook.xml.rels",
            format!(
                "<Relationships xmlns=\"{package}\"><Relationship Id=\"r1\" \
                 Type=\"{office}/worksheet\" Target=\"worksheets/sheet1.xml\"/></Relationships>"
            ),
        ),
        (
            "xl/worksheets/sheet1.xml",
            format!("<worksheet {main}><sheetData>{sheet}</sheetData></worksheet>"),
        ),
    ];
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, xml) in parts {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(xml.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// The number that `line` gives before `what`, 0 without such a line.
fn told(notices: &[Text], what: &str) -> usize {
    let mut lines = notices.iter().map(Text::to_string);
    let line = lines.find(|line| line.contains(what));
    line.map_or(0, |line| {
        let before = line.split(what).next().unwrap();
        let count = before.trim_end().rsplit(' ').nth(1).unwrap();
        count.parse().unwrap()
    })
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn mg_req_0461_no_cell_is_lost(
        above in 0..3_usize,
        rows in rows(),
        required in any::<bool>(),
    ) {
        let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("mergus-excel-property");
        RealFileSystem.create_dir_all(&folder).unwrap();
        let path = folder.join("any.xlsx");
        RealFileSystem.write(&path, &xlsx(above, &rows)).unwrap();
        let mut options = ExcelOptions { errors_null: true, ..ExcelOptions::default() };
        if required {
            options.required = vec!["Two".to_owned()];
        }
        let empty = |cell: &Cell| matches!(cell, Cell::Empty);
        let filled: Vec<&Vec<Cell>> = rows.iter().filter(|row| !row.iter().all(empty)).collect();
        // A header with nothing below it is no table, and the report says only that.
        let no_table = filled.is_empty();
        let (kept, left): (Vec<_>, Vec<_>) =
            filled.into_iter().partition(|row| !required || !empty(&row[1]));
        let count = |rows: &[&Vec<Cell>], is: fn(&Cell) -> bool| {
            rows.iter().flat_map(|row| row.iter()).filter(|cell| is(cell)).count()
        };

        let read = read_at(&path, &options, None).unwrap();
        prop_assert_eq!(read.rows.num_rows(), kept.len());
        if no_table {
            let said: Vec<String> = read.file.notices.iter().map(Text::to_string).collect();
            prop_assert_eq!(said, ["any.xlsx: sheet `S` holds no table and is not read"]);
            return Ok(());
        }
        prop_assert_eq!(told(&read.file.notices, "left out, without `Two`"), left.len());
        prop_assert_eq!(told(&read.file.notices, "above the header"), above);
        let errors = count(&kept, |cell| matches!(cell, Cell::Error));
        let formulas = count(&kept, |cell| matches!(cell, Cell::Formula));
        prop_assert_eq!(told(&read.file.notices, "with an error"), errors);
        prop_assert_eq!(told(&read.file.notices, "with a formula without value"), formulas);
        let values = count(&kept, |cell| !matches!(cell, Cell::Empty)) - errors - formulas;
        if !kept.is_empty() {
            let columns = read.rows.columns().iter().take(4);
            let given: usize = columns.map(|c| c.len() - c.null_count()).sum();
            prop_assert_eq!(given, values);
        }
    }
}
