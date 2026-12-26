//! What the cells of a workbook become in raw (MG-REQ-0461).

use serde_json::json;

use crate::files::world::source;
use crate::{data_type, excel, failed, put, rows, world};

#[test]
fn mg_req_0461_excel_cells_read_without_silent_loss() {
    let books = [("a.xlsx", "libreoffice/celdas.xlsx")];
    let mut world = world("cells", &books);
    let load = world.load(&excel(json!({}))).unwrap();
    assert_eq!(load.rows, 5);
    let columns = [
        "Zona",
        "Producto",
        "Monto",
        "Fecha",
        "Hora",
        "Activo",
        "_source_row",
    ];
    assert_eq!(
        rows(&world, &columns),
        [
            "Norte|Leche|2.0|2026-01-03T12:00:00|07:00:00|false|3",
            "Norte|Pan|1234.5|2026-01-02T00:00:00|06:30:00|true|2",
            "Sur|Miel|5.0|2026-01-06T00:00:00|10:00:00|false|6",
            "Sur|Queso|900.0|2026-01-04T00:00:00|08:00:00|true|4",
            "Sur|Vino||2026-01-05T00:00:00|09:00:00|true|5",
        ]
    );
    assert_eq!(
        rows(&world, &["_source_file", "_source_sheet"])[0],
        "a.xlsx|Hoja1"
    );
    assert_eq!(
        load.notices,
        [
            "a.xlsx, Hoja1: 1 cell of a merged range read in its first cell only, as it is not \
             text: a.xlsx, Hoja1, C4: \"900\"",
            "a.xlsx, Hoja1: 2 hidden rows read",
            "a.xlsx, Hoja1: 1 hidden column read",
        ]
    );
    // Read again, nothing changed: no row, and nothing to say.
    let again = world.load(&excel(json!({}))).unwrap();
    assert_eq!((again.rows, again.notices.len()), (0, 0));
}

#[test]
fn mg_req_0461_4_a_column_of_texts_and_numbers_is_told() {
    let mut told = world("told", &[("mar.xlsx", "openpyxl/abr.xlsx")]);
    let load = told.load(&excel(json!({}))).unwrap();
    assert_eq!(data_type(&told, "Fecha"), "Utf8");
    assert_eq!(
        load.notices,
        [
            "column `Fecha` is VARCHAR, because these cells are not dates as the others: \
             mar.xlsx, Hoja1, B2: \"03/04/2026\"",
            "column `Monto` is VARCHAR, because these cells are not numbers as the others: \
             mar.xlsx, Hoja1, C2: \"1.234,50\"",
        ]
    );
    // With the forms of the file, both columns have the type of their values.
    let forms = excel(json!({ "dates": "%d/%m/%Y", "decimal": "," }));
    let mut typed = world("typed", &[("mar.xlsx", "openpyxl/abr.xlsx")]);
    assert_eq!(typed.load(&forms).unwrap().notices, Vec::<String>::new());
    let read = rows(&typed, &["id", "Fecha", "Monto"]);
    assert_eq!(read, ["8|2026-04-03|1234.5", "9|2026-04-04|7.0"]);
    assert_eq!(data_type(&typed, "Fecha"), "Date32");
}

#[test]
fn mg_req_0461_4_a_value_that_does_not_fit_fails_with_its_cell() {
    let days = excel(json!({ "columns": { "Fecha": "DATE" }, "dates": "%d/%m/%Y" }));
    let mut world = world("unfit", &[("mar.xlsx", "openpyxl/mar.xlsx")]);
    let load = world.load(&days);
    let (code, message) = failed(&world, load);
    assert_eq!(code, "MG-0423");
    assert!(
        message.contains("mar.xlsx, Hoja1, B4: \"31/02/2026\""),
        "{message}"
    );
}

#[test]
fn mg_req_0461_5_an_error_fails_unless_the_table_reads_null() {
    let mut world = world("errors", &[("a.xlsx", "libreoffice/errores.xlsx")]);
    let load = world.load(&excel(json!({})));
    let (code, message) = failed(&world, load);
    assert_eq!(code, "MG-0422");
    assert!(message.contains("a.xlsx, Hoja1, B3: \"#N/A\""), "{message}");
    let load = world.load(&excel(json!({ "errors": "null" }))).unwrap();
    assert_eq!(rows(&world, &["id", "Monto"]), ["1|10", "2|", "3|"]);
    assert_eq!(load.notices.len(), 1);
}

#[test]
fn mg_req_0461_decisions_hold_for_the_columns_of_a_workbook() {
    let books = [("a.xlsx", "openpyxl/ene.xlsx")];
    let mut world = world("decided", &books);
    let mut decided = excel(json!({}));
    decided.file.value["pii"] = json!({ "orders.Cliente": "block" });
    world.load(&decided).unwrap();
    assert!(world.current().column_by_name("Cliente").is_none());
    assert_eq!(rows(&world, &["id", "Monto"]), ["1|10.0", "2|20.5"]);
}

#[test]
fn mg_req_0461_4_csv_files_are_read_in_the_forms_of_their_table() {
    let mut world = world("csv", &[]);
    let text = "id;fecha;monto\n1;03/02/2026;1.234,50\n2;04/02/2026;-7\n";
    world.write("a.csv", text.as_bytes());
    let table = json!({
        "path": "*.csv", "format": "csv", "delimiter": ";", "dates": "%d/%m/%Y", "decimal": ",",
    });
    world.load(&source(table.clone())).unwrap();
    let columns = ["id", "fecha", "monto", "_source_row"];
    assert_eq!(
        rows(&world, &columns),
        ["1|2026-02-03|1234.5|1", "2|2026-02-04|-7.0|2"]
    );
    assert_eq!(data_type(&world, "monto"), "Float64");

    // The type is that of raw: a later file that does not fit names its record.
    world.write("b.csv", b"id;fecha;monto\n3;31/02/2026;1,5\n");
    let error = world.load(&source(table)).unwrap_err();
    assert_eq!(error.code(), Some("MG-0423"));
    let cell = "b.csv, record 1, column `fecha`: \"31/02/2026\"";
    assert!(error.to_string().contains(cell), "{error}");
}

#[test]
fn mg_req_0454_a_workbook_that_excel_has_open_is_not_a_file() {
    let mut world = world("open", &[("a.xlsx", "openpyxl/ene.xlsx")]);
    world.write("~$a.xlsx", b"\x05owner");
    let load = world.load(&excel(json!({}))).unwrap();
    assert_eq!(load.files.len(), 1);
    put(&world, "empty.xlsx", "openpyxl/vacio.xlsx");
    assert_eq!(world.load(&excel(json!({}))).unwrap().rows, 0);
}
