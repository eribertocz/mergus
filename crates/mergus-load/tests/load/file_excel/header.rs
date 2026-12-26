//! Where the table of a sheet starts and ends (MG-REQ-0463).

use serde_json::json;

use super::{excel, failed, put, rows, world};

#[test]
fn mg_req_0463_header_and_totals() {
    let books = [("abr.xlsx", "openpyxl/titulo.xlsx")];
    let mut world = world("header", &books);
    let load = world.load(&excel(json!({ "required": "id" }))).unwrap();
    assert_eq!(
        rows(&world, &["id", "Producto", "Monto"]),
        ["1|Pan|1.5", "2|Leche|2.5"]
    );
    assert_eq!(
        load.notices,
        [
            "abr.xlsx, Hoja1: 1 row above the header",
            "abr.xlsx, Hoja1: 1 row left out, without `id`: abr.xlsx, Hoja1, B7: \"TOTAL\"",
        ]
    );
    // The header of a later file is where the names of raw are.
    put(&world, "may.xlsx", "libreoffice/titulo.xlsx");
    assert_eq!(
        world
            .load(&excel(json!({ "required": "id" })))
            .unwrap()
            .rows,
        2
    );
}

#[test]
fn mg_req_0463_2_a_sheet_without_a_header_shows_its_rows() {
    let books = [("a.xlsx", "openpyxl/sin_cabecera.xlsx")];
    let mut world = world("headless", &books);
    let load = world.load(&excel(json!({})));
    let (code, message) = failed(&world, load);
    assert_eq!(code, "MG-0426");
    assert!(message.contains("\n  1: 1 | a\n"), "{message}");
    // Two header rows, joined.
    put(&world, "a.xlsx", "libreoffice/dos_filas.xls");
    world.load(&excel(json!({ "header_rows": 2 }))).unwrap();
    assert_eq!(rows(&world, &["id", "Q1 Venta", "Q2 Costo"]), ["1|10|6"]);
}
