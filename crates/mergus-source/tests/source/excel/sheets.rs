//! Which sheets are read (MG-REQ-0462).

#![cfg(test)]

use mergus_source::ExcelOptions;

use super::{failure, read, sheets};

#[test]
fn mg_req_0462_1_several_tables_need_a_sheet() {
    for name in ["openpyxl/meses.xlsx", "libreoffice/meses.xls"] {
        let (code, message) = failure(name, &ExcelOptions::default());
        assert_eq!(code, "MG-0424");
        assert!(
            message.ends_with("`sheet = \"Enero\"`, `sheet = \"Febrero\"`"),
            "{message}"
        );
    }
}

#[test]
fn mg_req_0462_2_the_sheets_are_rows_of_one_table() {
    for name in ["openpyxl/meses.xlsx", "libreoffice/meses.xls"] {
        // The order of the workbook, not that of the key; the columns are matched by name.
        let read = read(name, &sheets(&["Febrero", "Ene*"])).unwrap();
        assert_eq!(read.types(), ["id BIGINT", "Monto BIGINT", "Canal VARCHAR"]);
        let rows = ["1|10||Enero|2", "2|20||Enero|3", "3|30|web|Febrero|2"];
        assert_eq!(read.lines(), rows, "{name}");
        assert_eq!(read.file.unread, Vec::<String>::new());
    }
}

#[test]
fn mg_req_0462_3_a_sheet_that_is_missing_hidden_or_no_table() {
    let (code, message) = failure("openpyxl/meses.xlsx", &sheets(&["Enero", "Marzo"]));
    assert_eq!(code, "MG-0425");
    assert_eq!(
        message,
        "`meses.xlsx` has no sheet `Marzo`; it has `Enero`, `Febrero`, `Oculta`, `Notas`, `Vacia`"
    );
    let hidden = read("openpyxl/meses.xlsx", &sheets(&["Oculta"])).unwrap();
    assert_eq!(hidden.lines(), ["9|90|Oculta|2"]);
    let all = read("openpyxl/meses.xlsx", &sheets(&["*"])).unwrap();
    assert_eq!(all.rows.num_rows(), 3);
    assert_eq!(
        all.file.notices,
        [
            "meses.xlsx: sheet `Notas` holds no table and is not read",
            "meses.xlsx: sheet `Vacia` holds no table and is not read",
        ]
    );
    let none = read("openpyxl/meses.xlsx", &sheets(&["Oc*"])).unwrap();
    assert_eq!(none.rows.num_rows(), 0);
    assert!(none.file.notices[0].ends_with("no visible sheet matches `Oc*`"));
    // Saved by Excel, with a hidden sheet, a very hidden one and a chart.
    for name in ["excel/any_sheets.xls", "excel/any_sheets.xlsb"] {
        let (_, message) = failure(name, &sheets(&["Chart"]));
        assert!(
            message.ends_with("it has `Visible`, `Hidden`, `VeryHidden`"),
            "{message}"
        );
    }
}

#[test]
fn mg_req_0462_5_a_sheet_left_out_is_told() {
    let read = read("openpyxl/meses.xlsx", &sheets(&["Enero"])).unwrap();
    assert_eq!(read.file.unread, ["Febrero"]);
    assert_eq!(read.rows.num_rows(), 2);
}
