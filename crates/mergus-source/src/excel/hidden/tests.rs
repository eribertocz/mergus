#![cfg(test)]

use std::io::{Cursor, Write as _};
use std::path::Path;

use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use mergus_ports::FileSystem;
use mergus_ports::real::RealFileSystem;
use mergus_sim::SimFileSystem;

use super::super::workbook::{ExcelScan, Workbook};
use super::{Hidden, attribute, holds, records, tags, xls_hidden, xlsb_hidden, xlsx_hidden};

#[test]
fn the_tags_of_a_sheet_are_found() {
    let xml = br#"<?xml version="1.0"?><x:row r="2" note="a>b" hidden="1"><c><v>1</v></c>
            </x:row><!-- <row r="9"/> --><row r="3"/><col min='1' max="2" hidden="true"/>"#;
    let mut found = Vec::new();
    tags(xml.as_slice(), |name, attributes| {
        let hidden = attribute(attributes, "hidden").map(str::to_owned);
        found.push((
            name.to_owned(),
            attribute(attributes, "r").map(str::to_owned),
            hidden,
        ));
    })
    .unwrap();
    let rows: Vec<_> = found
        .iter()
        .filter(|(name, ..)| name != "c" && name != "v")
        .collect();
    assert_eq!(
        rows[0],
        &("row".to_owned(), Some("2".to_owned()), Some("1".to_owned()))
    );
    assert_eq!(rows.last().unwrap().2.as_deref(), Some("true"));
}

#[test]
fn the_records_of_a_binary_part_are_read() {
    let mut kinds = Vec::new();
    let bytes = [0x9C, 0x01, 0x02, 7, 8, 0x3C, 0x00];
    records(bytes.as_slice(), |kind, data| {
        kinds.push((kind, data.to_vec()))
    })
    .unwrap();
    assert_eq!(kinds, [(156, vec![7, 8]), (60, vec![])]);
    assert!(records([0x01_u8, 0x05, 1].as_slice(), |_, _| ()).is_err());
}

#[test]
fn a_tag_that_the_file_cuts_ends() {
    let mut names = Vec::new();
    let mut each = |name: &str, _: &str| names.push(name.to_owned());
    tags(br#"<a><b c="d"#.as_slice(), &mut each).unwrap();
    assert_eq!(names, ["a", "b"]);
}

#[test]
fn a_run_holds_its_ends() {
    let runs = vec![(2, 4), (9, 9)];
    let held: Vec<u32> = (0..12).filter(|place| holds(&runs, *place)).collect();
    assert_eq!(held, [2, 3, 4, 9]);
}

/// A zip file with `parts`, each with its name.
fn package(parts: &[(&str, &[u8])]) -> Cursor<Vec<u8>> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in parts {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap()
}

/// The relationships of a workbook: `rId1` is the part `target`.
fn relationships(target: &str) -> String {
    format!("<Relationships><Relationship Id=\"rId1\" Target=\"{target}\"/></Relationships>")
}

#[test]
fn mg_req_0461_7_the_marks_of_an_xlsx_are_found() {
    let book = br#"<workbook><sheets><sheet name="S" r:id="rId1"/></sheets></workbook>"#;
    let sheet = br#"<worksheet><cols><col min="1" max="1"/><col min="3" max="4" hidden="1"/></cols>
        <sheetData><row r="1"/><row r="2" hidden="1"/><row hidden="1"/><row r="5" hidden="true"/>
        <row r="6" hidden="0"/></sheetData></worksheet>"#;
    let rels = relationships("sheet.xml");
    let file = package(&[
        ("xl/workbook.xml", book),
        ("xl/_rels/workbook.xml.rels", rels.as_bytes()),
        ("xl/sheet.xml", sheet),
    ]);
    let expected = Hidden {
        rows: vec![(1, 2), (4, 4)],
        columns: vec![(2, 3)],
    };
    assert_eq!(xlsx_hidden(file.clone(), 0).unwrap(), expected);
    assert!(xlsx_hidden(file, 1).is_err());
}

/// A record of an `.xlsb` of the kind `kind`, written as the file writes it.
fn record(kind: &[u8], data: &[u8]) -> Vec<u8> {
    [kind, &[u8::try_from(data.len()).unwrap()], data].concat()
}

#[test]
fn mg_req_0461_7_the_marks_of_an_xlsb_are_found() {
    let id: Vec<u8> = "rId1".encode_utf16().flat_map(u16::to_le_bytes).collect();
    let bundle = [&[0; 8], &4_u32.to_le_bytes()[..], &id].concat();
    // `BrtFileVersion`, then the sheet.
    let book = [
        record(&[0x80, 0x01], &[0; 12]),
        record(&[0x9C, 0x01], &bundle),
    ]
    .concat();
    let row = |row: u32, flags: u8| {
        let data = [&row.to_le_bytes()[..], &[0; 7], &[flags]].concat();
        record(&[0], &data)
    };
    let column = |first: u32, last: u32, flags: u8| {
        let data = [
            &first.to_le_bytes()[..],
            &last.to_le_bytes(),
            &[0; 8],
            &[flags],
        ];
        record(&[60], &data.concat())
    };
    let sheet = [
        column(0, 0, 0),
        column(1, 2, 1),
        column(3, 3, 2),
        row(0, 0),
        row(1, 0x10),
        row(2, 0x30),
        row(3, 0x20),
    ]
    .concat();
    let file = package(&[
        ("xl/workbook.bin", &book),
        (
            "xl/_rels/workbook.bin.rels",
            relationships("sheet.bin").as_bytes(),
        ),
        ("xl/sheet.bin", &sheet),
    ]);
    let expected = Hidden {
        rows: vec![(1, 2)],
        columns: vec![(1, 2)],
    };
    assert_eq!(xlsb_hidden(file, 0).unwrap(), expected);
}

#[test]
fn mg_req_0461_7_the_marks_of_an_xls_are_found() {
    let record = |kind: u16, data: &[u8]| {
        let length = u16::try_from(data.len()).unwrap();
        [&kind.to_le_bytes()[..], &length.to_le_bytes(), data].concat()
    };
    let row = |row: u16, flags: u8| {
        let mut data = [0_u8; 16];
        data[..2].copy_from_slice(&row.to_le_bytes());
        data[12] = flags;
        record(0x0208, &data)
    };
    let column =
        |place: u8, flags: u8| record(0x007D, &[place, 0, place, 0, 0, 0, 0, 0, flags, 0, 0, 0]);
    let (start, end) = (record(0x0809, &[0; 16]), record(0x000A, &[]));
    // The workbook: its start, the place of its only sheet and its end.
    let place = start.len() + 12 + end.len();
    let sheet = [&u32::try_from(place).unwrap().to_le_bytes()[..], &[0; 4]].concat();
    let book = [start.clone(), record(0x0085, &sheet), end.clone()].concat();
    assert_eq!(book.len(), place);
    // A chart inside the sheet, between its rows.
    let rows = [column(0, 0), column(2, 1), row(0, 0), row(1, 0x20)].concat();
    let after = [row(2, 0x20), row(3, 0)].concat();
    let sheet = [&start[..], &rows, &start, &end, &after, &end].concat();

    let mut file = cfb::CompoundFile::create(Cursor::new(Vec::new())).unwrap();
    let mut stream = file.create_stream("Workbook").unwrap();
    stream.write_all(&[book, sheet].concat()).unwrap();
    drop(stream);
    let expected = Hidden {
        rows: vec![(1, 2)],
        columns: vec![(2, 2)],
    };
    assert_eq!(xls_hidden(file.into_inner(), 0).unwrap(), expected);
}

/// A file that cannot be read fails, unlike one that says nothing of what it hides.
#[test]
fn mg_req_0461_7_a_file_that_cannot_be_read_fails() {
    let books = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/source/excel/workbooks");
    let whole = RealFileSystem
        .read(&books.join("openpyxl/ene.xlsx"))
        .unwrap();
    let files = SimFileSystem::new();
    let path = Path::new("/a.xlsx");
    files.write(path, &whole).unwrap();
    let scan = ExcelScan {
        fs: &files,
        path,
        relative: "a.xlsx",
        personal: &|_| false,
    };
    let book = Workbook::open(scan).unwrap();
    assert!(book.hidden("Hoja1").unwrap().is_some());
    // The parts of the workbook, still compressed, no longer hold what they did.
    let mut spoiled = whole.clone();
    let content = b"xl/worksheets/sheet1.xml";
    let at = whole
        .windows(content.len())
        .position(|part| part == content)
        .unwrap();
    spoiled[at + content.len()..][..40].fill(0xFF);
    files.write(path, &spoiled).unwrap();
    assert!(book.hidden("Hoja1").is_err());
}
