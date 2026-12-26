//! Excel files read cell by cell (MG-REQ-0461 to MG-REQ-0463). The workbooks of `workbooks/` were
//! saved by Excel (`excel/SOURCE` says where from), LibreOffice and openpyxl; what each holds was
//! written here by hand, from the workbook.

#![cfg(test)]

mod header;
#[cfg(target_os = "linux")]
mod memory;
mod property;
mod sheets;

use std::path::{Path, PathBuf};

use arrow::array::{Array, AsArray, RecordBatch};
use arrow::compute::{cast, concat_batches};
use arrow::datatypes::{DataType, TimeUnit};
use mergus_ports::FileSystem;
use mergus_ports::real::RealFileSystem;
use mergus_project::{ConfigFile, Source};
use mergus_source::{
    ExcelField, ExcelFile, ExcelOptions, ExcelRead, ExcelScan, FileReadError, KnownNames,
    TextForms, describe_workbook, file_options, read_workbook,
};
use serde_json::json;

/// What a workbook gives: what was described, and its rows.
struct Read {
    file: ExcelFile,
    rows: RecordBatch,
}

/// The path of the test workbook `name`.
fn workbook(name: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    root.join("tests/source/excel/workbooks").join(name)
}

/// The Arrow type of the raw type `data_type`.
fn arrow(data_type: &str) -> DataType {
    match data_type {
        "BIGINT" => DataType::Int64,
        "DOUBLE" => DataType::Float64,
        "BOOLEAN" => DataType::Boolean,
        "DATE" => DataType::Date32,
        "TIMESTAMP" => DataType::Timestamp(TimeUnit::Microsecond, None),
        "TIME" => DataType::Time64(TimeUnit::Microsecond),
        _ => DataType::Utf8,
    }
}

/// Reads the workbook at `path` with `options`, each column in the type its cells give.
fn read_at(
    path: &Path,
    options: &ExcelOptions,
    known: Option<KnownNames<'_>>,
) -> Result<Read, FileReadError> {
    let name = path.file_name().unwrap().to_string_lossy().into_owned();
    let personal = |text: &str| text.contains('@');
    let scan = ExcelScan {
        fs: &RealFileSystem,
        path,
        relative: &name,
        personal: &personal,
    };
    let mut keep = |names: &[String]| {
        let field = |raw: &String| ExcelField {
            raw: raw.clone(),
            read: raw != "Blocked",
            shown: raw != "Secret",
        };
        names.iter().map(field).collect()
    };
    let file = describe_workbook(scan, options, known, &mut keep)?;
    let reads: Vec<ExcelRead> = file
        .names
        .iter()
        .zip(&file.stats)
        .enumerate()
        .filter(|(_, (raw, _))| *raw != "Blocked")
        .map(|(field, (raw, stats))| ExcelRead {
            raw: raw.clone(),
            field,
            data_type: arrow(stats.data_type()),
            shown: true,
        })
        .collect();
    let mut batches = Vec::new();
    read_workbook(scan, options, (&file, &reads), &mut |batch| {
        batches.push(batch);
        Ok(())
    })?;
    let schema = batches
        .first()
        .map(RecordBatch::schema)
        .unwrap_or_else(|| arrow::datatypes::Schema::empty().into());
    let rows = concat_batches(&schema, &batches).unwrap();
    Ok(Read { file, rows })
}

/// Reads the test workbook `name` with `options`.
fn read(name: &str, options: &ExcelOptions) -> Result<Read, FileReadError> {
    read_at(&workbook(name), options, None)
}

/// The code and the message of the failure to read `name` with `options`.
fn failure(name: &str, options: &ExcelOptions) -> (&'static str, String) {
    let error = read(name, options).err().unwrap();
    (error.code().unwrap(), error.to_string())
}

impl Read {
    /// Each column of raw as `name TYPE`.
    fn types(&self) -> Vec<String> {
        let columns = self.file.names.iter().zip(&self.file.stats);
        columns
            .map(|(name, stats)| format!("{name} {}", stats.data_type()))
            .collect()
    }

    /// Each row as text, its values between `|`, with nothing for NULL.
    fn lines(&self) -> Vec<String> {
        let columns: Vec<_> = self
            .rows
            .columns()
            .iter()
            .map(|column| cast(column, &DataType::Utf8).unwrap())
            .collect();
        (0..self.rows.num_rows())
            .map(|row| {
                let values = columns.iter().map(|column| {
                    let column = column.as_string::<i32>();
                    if column.is_null(row) {
                        ""
                    } else {
                        column.value(row)
                    }
                });
                values.collect::<Vec<_>>().join("|")
            })
            .collect()
    }
}

/// Options that read the sheets `sheets`.
fn sheets(sheets: &[&str]) -> ExcelOptions {
    ExcelOptions {
        sheets: sheets.iter().map(|sheet| (*sheet).to_owned()).collect(),
        ..ExcelOptions::default()
    }
}

/// Options whose table is `range`.
fn range(range: &str) -> ExcelOptions {
    let table = json!({ "path": "*", "format": "excel", "range": range });
    let value = json!({ "kind": "files", "location": "data", "tables": { "t": table } });
    let source = Source {
        name: "books".to_owned(),
        file: ConfigFile {
            path: "sources/books.toml".to_owned(),
            canonical: value.to_string(),
            value,
        },
    };
    file_options(&source, "t").unwrap().excel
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
    let cases: [(&str, &[u8], &str); 5] = [
        ("a.xlsx", b"id;amount\n1;2\n", "it holds text, such as CSV"),
        (
            "b.xls",
            b"<html><table></table></html>",
            "it holds a web page",
        ),
        (
            "c.xls",
            b"<?xml version=\"1.0\"?><Workbook/>",
            "it holds XML",
        ),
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
    for (name, bytes, says) in cases {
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

#[test]
fn mg_req_0461_7_cells_keep_their_value_and_their_type() {
    let types = [
        "Zona VARCHAR",
        "Producto VARCHAR",
        "Monto DOUBLE",
        "Fecha TIMESTAMP",
        "Hora TIME",
        "Activo BOOLEAN",
    ];
    let rows = [
        "Norte|Pan|1234.5|2026-01-02T00:00:00|06:30:00|true|Hoja1|2",
        "Norte|Leche|2.0|2026-01-03T12:00:00|07:00:00|false|Hoja1|3",
        "Sur|Queso|900.0|2026-01-04T00:00:00|08:00:00|true|Hoja1|4",
        "Sur|Vino||2026-01-05T00:00:00|09:00:00|true|Hoja1|5",
        "Sur|Miel|5.0|2026-01-06T00:00:00|10:00:00|false|Hoja1|6",
    ];
    for name in [
        "openpyxl/celdas.xlsx",
        "libreoffice/celdas.xlsx",
        "libreoffice/celdas.xls",
    ] {
        let read = read(name, &ExcelOptions::default()).unwrap();
        assert_eq!(read.types(), types, "{name}");
        assert_eq!(read.lines(), rows, "{name}");
        let file = name.split('/').next_back().unwrap();
        let notices = [
            format!(
                "{file}, Hoja1: 1 cell of a merged range read in its first cell only, as it is \
                 not text: {file}, Hoja1, C4: \"900\""
            ),
            format!("{file}, Hoja1: 2 hidden rows read"),
            format!("{file}, Hoja1: 1 hidden column read"),
        ];
        assert_eq!(read.file.notices, notices, "{name}");
    }
}

#[test]
fn mg_req_0461_7_dates_follow_the_system_of_the_workbook() {
    // Both show 1 January 2021 in A1 and 2 January in A2: 44197 and 42735 as they are stored.
    for name in ["excel/date.xlsb", "excel/date_1904.xlsb"] {
        let read = read(name, &range("A1:B3")).unwrap();
        // A3 shows 255:10:10, a duration that no type holds.
        assert_eq!(read.types(), ["2021-01-01 VARCHAR", "15 BIGINT"], "{name}");
        let rows = ["2021-01-02|16|Sheet1|2", "255:10:10|17|Sheet1|3"];
        assert_eq!(read.lines(), rows, "{name}");
    }
}

#[test]
fn mg_req_0461_5_an_error_and_a_formula_without_value_fail() {
    for name in ["openpyxl/errores.xlsx", "libreoffice/errores.xlsx"] {
        let (code, message) = failure(name, &ExcelOptions::default());
        assert_eq!(code, "MG-0422");
        let says = "2 cells hold no value: errores.xlsx, Hoja1, B3: \"#N/A\"; errores.xlsx, \
                    Hoja1, B4: \"#REF!\"; correct them, or set `errors = \"null\"`";
        assert!(message.starts_with(says), "{message}");
    }
    let null = ExcelOptions {
        errors_null: true,
        ..ExcelOptions::default()
    };
    let read_null = read("openpyxl/errores.xlsx", &null).unwrap();
    assert_eq!(
        read_null.lines(),
        ["1|10|Hoja1|2", "2||Hoja1|3", "3||Hoja1|4"]
    );
    assert_eq!(read_null.file.notices.len(), 1);
    assert!(read_null.file.notices[0].contains("2 cells with an error read as NULL"));
    // The errors that Excel 365 writes, saved by it, in B2 to B10 of the sheet `Cached`.
    let new = ExcelOptions {
        errors_null: true,
        ..sheets(&["Cached"])
    };
    let read_new = read("excel/new_error_values.xlsx", &new).unwrap();
    assert_eq!(read_new.rows.num_rows(), 9);
    assert!(read_new.file.notices[0].contains("9 cells with an error"));

    // openpyxl computes nothing, LibreOffice stores what it computes (MG-REQ-0461.6).
    let (code, message) = failure("openpyxl/formula.xlsx", &ExcelOptions::default());
    assert_eq!(code, "MG-0422");
    assert!(
        message.contains("open the file in Excel and save it"),
        "{message}"
    );
    let computed = read("libreoffice/formula.xlsx", &ExcelOptions::default()).unwrap();
    assert_eq!(computed.lines(), ["1|2|Hoja1|2", "2|4|Hoja1|3"]);
}

#[test]
fn mg_req_0461_8_a_merged_text_is_in_each_of_its_cells() {
    // Saved by Excel: A1:A2, B1:B2 and so on are merged, and C1:D2 in both directions.
    for name in ["excel/merged_range.xlsx", "excel/merged_range.xls"] {
        let options = ExcelOptions {
            header_row: Some(1),
            ..sheets(&["Sheet1"])
        };
        let read = read(name, &options).unwrap();
        assert_eq!(
            read.lines(),
            [
                "A1|B1|C1|C1|E1|F1|G1|H1|Sheet1|2",
                "A3|B3|C3|C3|E3|F3|G3|H3|Sheet1|3",
                "A4|B4|C4|C4|E4|F4|G4|H4|Sheet1|4",
            ],
            "{name}"
        );
    }
}

#[test]
fn mg_req_0461_4_texts_are_read_in_the_forms_of_the_table() {
    let forms = ExcelOptions {
        forms: TextForms {
            dates: Some("%d/%m/%Y".to_owned()),
            decimal: Some(",".to_owned()),
        },
        ..ExcelOptions::default()
    };
    let fits = read("openpyxl/abr.xlsx", &forms).unwrap();
    assert_eq!(fits.types(), ["id BIGINT", "Fecha DATE", "Monto DOUBLE"]);
    let rows = ["8|2026-04-03|1234.5|Hoja1|2", "9|2026-04-04|7.0|Hoja1|3"];
    assert_eq!(fits.lines(), rows);
    // 31 February and `n/d` are of no form, and a code with zeros is a text.
    let not = read("openpyxl/mar.xlsx", &forms).unwrap();
    assert_eq!(
        not.types(),
        [
            "id BIGINT",
            "Fecha VARCHAR",
            "Monto VARCHAR",
            "Codigo VARCHAR"
        ]
    );
    let odd = |place: usize| not.file.stats[place].odd().unwrap().1.to_string();
    assert_eq!(odd(1), "mar.xlsx, Hoja1, B4: \"31/02/2026\"");
    assert_eq!(odd(2), "mar.xlsx, Hoja1, C4: \"n/d\"");
    assert_eq!(not.file.stats[3].odd(), None);
    assert_eq!(not.lines()[0], "5|03/03/2026|1.234,50|007|Hoja1|2");
}

#[test]
fn mg_req_0461_3_a_number_that_excel_rounded_is_told() {
    let read = read("openpyxl/largo.xlsx", &ExcelOptions::default()).unwrap();
    assert_eq!(read.types(), ["id BIGINT", "Cuenta BIGINT"]);
    let rounded = &read.file.stats[1].rounded;
    let named = "largo.xlsx, Hoja1, B2: \"1234567890123456\"";
    assert_eq!(rounded.to_string(), named);
}
