//! What the content of a file says it is, whatever its name (MG-REQ-0461.1).

#![cfg(test)]

use mergus_ports::FileSystem;
use mergus_ports::real::RealFileSystem;
use mergus_source::ExcelOptions;

use super::{failure, range, read, read_at, workbook};

/// Files that are no workbook: the name, the content and what the failure says it is.
const CASES: [(&str, &[u8], &str); 10] = [
    ("a.xlsx", b"id;amount\n1;2\n", "it holds text, such as CSV"),
    (
        "b.xls",
        b"<html><table></table></html>",
        "it holds a web page",
    ),
    (
        "b1.xls",
        b"\n<!DOCTYPE html><p>1</p>",
        "it holds a web page",
    ),
    ("b2.xls", b"<html><p>1</p></html>", "it holds a web page"),
    (
        "b3.xls",
        b"<div><table></table></div>",
        "it holds a web page",
    ),
    (
        "c.xls",
        b"<?xml version=\"1.0\"?><Workbook/>",
        "it holds XML",
    ),
    ("d1.xlsx", b"a\0b", "it holds data of another kind"),
    ("d2.xlsx", b"a\xFFb", "it holds data of another kind"),
    (
        "d.xlsx",
        b"\x89PNG\r\n\x1a\n\0\0",
        "it holds data of another kind",
    ),
    (
        "e.xlsx",
        b"PK\x05\x06\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0",
        "it holds a zip of other",
    ),
];

/// A compound file, as an old Word document is.
fn document() -> Vec<u8> {
    let mut word = cfb::CompoundFile::create(std::io::Cursor::new(Vec::new())).unwrap();
    word.create_stream("WordDocument").unwrap();
    word.into_inner().into_inner()
}

#[test]
fn mg_req_0461_1_a_workbook_is_told_by_its_content() {
    // Saved by Excel in each format: `Cell_A1` and `Cell_B1` above `Cell_A2` and `Cell_B2`.
    let macros = read("excel/simple_range.xlsm", &ExcelOptions::default()).unwrap();
    assert_eq!(macros.types(), ["Cell_A1 VARCHAR", "Cell_B1 VARCHAR"]);
    assert_eq!(macros.lines(), ["Cell_A2|Cell_B2|Sheet1|2"]);
    // `.xlsb`, its first row a date and 15 (range, as it has no header).
    let binary = read("excel/date.xlsb", &range("A1:B2")).unwrap();
    assert_eq!(binary.types(), ["2021-01-01 DATE", "15 BIGINT"]);
    assert_eq!(binary.lines(), ["2021-01-02|16|Sheet1|2"]);
    let (code, message) = failure("excel/password_protected.xlsx", &ExcelOptions::default());
    assert_eq!(code, "MG-0421");
    assert!(
        message.contains("has a password; open it in Excel"),
        "{message}"
    );
    not_workbooks();
}

/// Files that are no workbook, whatever their name, say what they are.
fn not_workbooks() {
    let folder = crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), "mergus-not-workbooks");
    let word = document();
    let more: (&str, &[u8], &str) = ("c1.xls", &word, "it holds another kind of document");
    for (name, bytes, says) in CASES.into_iter().chain([more]) {
        let path = folder.join(name);
        RealFileSystem.write(&path, bytes).unwrap();
        let error = read_at(&path, &ExcelOptions::default(), None)
            .err()
            .unwrap();
        assert_eq!(error.code(), Some("MG-0421"), "{name}: {error}");
        assert!(error.to_string().contains(says), "{name}: {error}");
    }
    // A workbook under another name is still read.
    let path = folder.join("export.dat");
    let bytes = RealFileSystem.read(&workbook("openpyxl/ene.xlsx")).unwrap();
    RealFileSystem.write(&path, &bytes).unwrap();
    let read = read_at(&path, &ExcelOptions::default(), None).unwrap();
    assert_eq!(read.rows.num_rows(), 2);
}
