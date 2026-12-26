//! The keys of a table of Excel files, and the types raw holds (MG-REQ-0461, MG-REQ-0462).

#![cfg(test)]

use std::path::Path;

use arrow::datatypes::DataType;
use mergus_ports::FileSystem;
use mergus_ports::real::RealFileSystem;
use mergus_source::{
    ExcelField, ExcelOptions, ExcelRead, ExcelScan, describe_workbook, read_workbook,
};
use serde_json::json;

use super::{declared, property, read_at, sheets, workbook};

#[test]
fn mg_req_0461_the_keys_of_a_table_are_read() {
    let excel = |sheet: serde_json::Value| {
        let keys = json!({
            "path": ["2026/*.xlsx", "b.xlsx"], "format": "excel", "sheet": sheet,
            "required": ["id"], "errors": "null", "dates": "%d/%m/%Y", "decimal": ",",
            "header_rows": 2,
        });
        declared(keys)
    };
    let one = excel(json!("Enero"));
    assert_eq!(one.excel.sheets, ["Enero"]);
    assert_eq!(one.excel.required, ["id"]);
    assert!(one.excel.errors_null);
    assert_eq!(one.excel.header_rows, 2);
    assert_eq!(one.excel.forms.dates.as_deref(), Some("%d/%m/%Y"));
    assert_eq!(one.excel.forms.decimal.as_deref(), Some(","));
    let raise = declared(json!({ "path": "*", "format": "excel", "errors": "fail" }));
    assert!(!raise.excel.errors_null);

    // MG-REQ-0462.5: which sheets of which files the table reads.
    let two = excel(json!(["Enero", "Feb*"]));
    assert_eq!(two.excel.sheets, ["Enero", "Feb*"]);
    assert!(two.reads_sheet("2026/a.xlsx", "Enero"));
    assert!(two.reads_sheet("b.xlsx", "Febrero"));
    assert!(!two.reads_sheet("b.xlsx", "Marzo"));
    assert!(!two.reads_sheet("2025/a.xlsx", "Enero"));

    let csv = declared(json!({
        "path": "*", "format": "csv", "sheet": "Enero", "delimiter": ";", "header": true,
        "null": "-",
    }));
    assert!(!csv.reads_sheet("a.csv", "Enero"));
    assert_eq!(csv.csv.delimiter.as_deref(), Some(";"));
    assert_eq!(csv.csv.header, Some(true));
    assert_eq!(csv.csv.null.as_deref(), Some("-"));
    assert_eq!(csv.csv.encoding, "utf-8");
}

/// The scan of the workbook at `path`, which nothing hides.
fn scan(path: &Path) -> ExcelScan<'_> {
    ExcelScan {
        fs: &RealFileSystem,
        path,
        relative: "ene.xlsx",
        personal: &|_| false,
    }
}

/// Every column of `names`, read and shown.
fn keep(names: &[String]) -> Vec<ExcelField> {
    let field = |raw: &String| ExcelField {
        raw: raw.clone(),
        read: true,
        shown: true,
    };
    names.iter().map(field).collect()
}

/// A cell that does not fit the type raw holds fails, named, and no row of the file is given.
#[test]
fn mg_req_0461_4_a_cell_that_does_not_fit_raw_gives_no_row() {
    let path = workbook("openpyxl/ene.xlsx");
    let scan = scan(&path);
    let options = ExcelOptions::default();
    let file = describe_workbook(scan, &options, None, &mut keep).unwrap();
    assert_eq!(file.rows, 2);
    // `Monto` holds 10 and 20.5; `Cliente`, a name.
    for (field, data_type, cell) in [
        (3, DataType::Int64, "ene.xlsx, Hoja1, D3: \"20.5\""),
        (2, DataType::Decimal128(10, 2), "ene.xlsx, Hoja1, C2"),
    ] {
        let reads = [ExcelRead {
            raw: file.names[field].clone(),
            field,
            data_type,
            shown: true,
        }];
        let mut batches = 0;
        let read = read_workbook(scan, &options, (&file, &reads), &mut |_| {
            batches += 1;
            Ok(())
        });
        let error = read.unwrap_err();
        assert_eq!(error.code(), Some("MG-0423"));
        assert!(error.to_string().contains(cell), "{error}");
        assert_eq!(batches, 0);
    }
}

/// A sheet with a header and no row gives no batch.
#[test]
fn mg_req_0454_5_a_sheet_without_rows_gives_nothing() {
    let options = ExcelOptions {
        header_row: Some(3),
        ..sheets(&["Hoja1"])
    };
    let path = workbook("openpyxl/ene.xlsx");
    let scan = scan(&path);
    let file = describe_workbook(scan, &options, None, &mut keep).unwrap();
    assert_eq!((file.names.len(), file.rows), (4, 0));
    let mut batches = 0;
    read_workbook(scan, &options, (&file, &[]), &mut |_| {
        batches += 1;
        Ok(())
    })
    .unwrap();
    assert_eq!(batches, 0);
}

/// MG-REQ-0461.7: a file that does not say what is hidden where a workbook does is read.
#[test]
fn mg_req_0461_7_a_file_that_hides_the_marks_is_told() {
    let folder = crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), "mergus-no-marks");
    let path = folder.join("a.xlsx");
    let text = |text: &str| format!("<c t=\"inlineStr\"><is><t>{text}</t></is></c>");
    let sheet = format!("<row>{}</row><row>{}</row>", text("Uno"), text("x"));
    let bytes = property::package_with(&sheet, " xmlns:x=\"urn:x\" x:id=\"no\"");
    RealFileSystem.write(&path, &bytes).unwrap();
    let read = read_at(&path, &ExcelOptions::default(), None).unwrap();
    assert_eq!(read.lines(), ["x|S|2"]);
    let notice = "a.xlsx, S: the file does not tell which rows are hidden; all are read";
    assert_eq!(read.file.notices, [notice]);
}
