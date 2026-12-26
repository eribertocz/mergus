//! Where a table starts and which rows it leaves out (MG-REQ-0463).

#![cfg(test)]

use mergus_source::{ExcelOptions, KnownNames};

use super::{Read, failure, range, read, read_at, sheets, workbook};

/// Options whose header has `rows` rows, the first of them `first` when it is given.
fn header(first: Option<u32>, rows: u32) -> ExcelOptions {
    ExcelOptions {
        header_row: first,
        header_rows: rows,
        ..ExcelOptions::default()
    }
}

#[test]
fn mg_req_0463_1_the_header_is_found_below_a_title() {
    for name in ["openpyxl/titulo.xlsx", "libreoffice/titulo.xlsx"] {
        let read = read(name, &ExcelOptions::default()).unwrap();
        assert_eq!(
            read.types(),
            ["id BIGINT", "Producto VARCHAR", "Monto DOUBLE"]
        );
        // Row 5 is empty; without `required`, the total stays.
        let rows = [
            "1|Pan|1.5|Hoja1|4",
            "2|Leche|2.5|Hoja1|6",
            "|TOTAL|4.0|Hoja1|7",
        ];
        assert_eq!(read.lines(), rows, "{name}");
        assert_eq!(
            read.file.notices,
            ["titulo.xlsx, Hoja1: 1 row above the header"]
        );
    }
    let one = read("openpyxl/una_columna.xlsx", &ExcelOptions::default()).unwrap();
    assert_eq!(one.lines(), ["Ana|Hoja1|2", "Luis|Hoja1|3"]);
    let none = read("openpyxl/vacio.xlsx", &ExcelOptions::default()).unwrap();
    assert_eq!((none.rows.num_rows(), none.file.names.len()), (0, 0));
}

/// Reads `name` into a table that holds the columns `held`.
fn read_into(name: &str, held: &[&str]) -> Result<Read, mergus_source::FileReadError> {
    let names: Vec<String> = held.iter().map(|name| (*name).to_owned()).collect();
    let shared = |found: &[String]| found.iter().filter(|name| names.contains(name)).count();
    let known = KnownNames {
        names: &names,
        shared: &shared,
    };
    read_at(&workbook(name), &ExcelOptions::default(), Some(known))
}

#[test]
fn mg_req_0463_1_a_later_file_is_read_by_the_names_raw_holds() {
    let read = read_into("openpyxl/titulo.xlsx", &["Monto", "Producto", "Otra"]).unwrap();
    assert_eq!(read.rows.num_rows(), 3);
    // Numbers in the first row would never be found as a header.
    let numbers = read_into("openpyxl/sin_cabecera.xlsx", &["2", "b"]).unwrap();
    assert_eq!(numbers.lines(), ["3|c|Hoja1|3"]);
    // One name of two is no header, and none is another table (MG-REQ-0464.5).
    let one = read_into("openpyxl/titulo.xlsx", &["Monto", "Otra"])
        .err()
        .unwrap();
    assert_eq!(one.code(), Some("MG-0426"));
    let none = read_into("openpyxl/titulo.xlsx", &["Otra", "Mas"])
        .err()
        .unwrap();
    assert_eq!(none.code(), Some("MG-0428"));
    assert_eq!(
        none.to_string(),
        "`titulo.xlsx` shares no column with its table, which has `Otra`, `Mas`; it has `id`, \
         `Producto`, `Monto`. Move it out of `path`, or give it a table of its own"
    );
}

#[test]
fn mg_req_0463_2_without_a_header_the_first_rows_are_shown() {
    let (code, message) = failure("openpyxl/sin_cabecera.xlsx", &ExcelOptions::default());
    assert_eq!(code, "MG-0426");
    assert_eq!(
        message,
        "no row of sheet `Hoja1` of `sin_cabecera.xlsx` is the header of a table; set \
         `header_row` or `range`. Its first rows:\n  1: 1 | a\n  2: 2 | b\n  3: 3 | c"
    );
    let row = read("openpyxl/titulo.xlsx", &header(Some(4), 1)).unwrap();
    assert_eq!(row.types(), ["1 BIGINT", "Pan VARCHAR", "1.5 DOUBLE"]);
    assert_eq!(row.lines(), ["2|Leche|2.5|Hoja1|6", "|TOTAL|4.0|Hoja1|7"]);
    assert_eq!(
        row.file.notices,
        ["titulo.xlsx, Hoja1: 2 rows above the header"]
    );
    let open = read("openpyxl/titulo.xlsx", &range("B3:C")).unwrap();
    assert_eq!(
        open.lines(),
        ["Pan|1.5|Hoja1|4", "Leche|2.5|Hoja1|6", "TOTAL|4.0|Hoja1|7"]
    );
    // The title, `id`, 1 and 2.
    assert_eq!(
        open.file.notices,
        ["titulo.xlsx, Hoja1: 4 cells outside `range`"]
    );
    let closed = read("openpyxl/titulo.xlsx", &range("A3:C6")).unwrap();
    assert_eq!(closed.lines(), ["1|Pan|1.5|Hoja1|4", "2|Leche|2.5|Hoja1|6"]);
}

#[test]
fn mg_req_0463_3_a_header_of_two_rows_is_joined() {
    for name in ["openpyxl/dos_filas.xlsx", "libreoffice/dos_filas.xls"] {
        let read = read(name, &header(None, 2)).unwrap();
        let names = ["id", "Q1 Venta", "Q1 Costo", "Q2 Venta", "Q2 Costo"];
        assert_eq!(read.file.names, names, "{name}");
        assert_eq!(read.lines(), ["1|10|5|20|6|Hoja1|3"]);
    }
}

#[test]
fn mg_req_0463_5_rows_without_a_required_column_are_left_out() {
    let required = |columns: &[&str]| ExcelOptions {
        required: columns.iter().map(|name| (*name).to_owned()).collect(),
        ..ExcelOptions::default()
    };
    let without = read("openpyxl/titulo.xlsx", &required(&["id"])).unwrap();
    assert_eq!(
        without.lines(),
        ["1|Pan|1.5|Hoja1|4", "2|Leche|2.5|Hoja1|6"]
    );
    assert_eq!(
        without.file.notices[1],
        "titulo.xlsx, Hoja1: 1 row left out, without `id`: titulo.xlsx, Hoja1, B7: \"TOTAL\""
    );
    let (code, message) = failure("openpyxl/titulo.xlsx", &required(&["id", "Zona"]));
    assert_eq!(code, "MG-0427");
    assert!(
        message.contains("has no column `Zona`, which `required` names"),
        "{message}"
    );
    let sheets = sheets(&["Hoja1"]);
    assert_eq!(
        read("openpyxl/titulo.xlsx", &sheets)
            .unwrap()
            .rows
            .num_rows(),
        3
    );
}
