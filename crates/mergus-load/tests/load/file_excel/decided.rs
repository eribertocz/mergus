//! What the load decides on each column of a file, and what its report says of it
//! (MG-REQ-0461.4, MG-REQ-0406).

#![cfg(test)]

use mergus_security::{PiiKey, SecretString};
use mergus_source::file_options;
use serde_json::json;

use super::{data_type, excel, put, rows, world};
use crate::files::world::source;

/// The report line of the column `Nota` of `contactos.xlsx`, whose cell D4 looks personal.
const NOTE: &str = "column `Nota` is VARCHAR, because these cells are not numbers as the others: \
                    a.xlsx, Hoja1, D4";

#[test]
fn mg_req_0406_the_cells_that_look_personal_are_not_shown() {
    let books = [("a.xlsx", "openpyxl/contactos.xlsx")];
    let mut world = world("personal", &books);
    let load = world.load(&excel(json!({}))).unwrap();
    // Every value of `Dato` is an email, and one of the three of `Nota`.
    let held: Vec<&str> = load.held.iter().map(|held| held.column.as_str()).collect();
    assert_eq!(held, ["Dato"]);
    assert!(world.current().column_by_name("Dato").is_none());
    assert_eq!(load.notices, [NOTE]);
    // The name of a sheet is not a value of the source: no name of one holds the column out.
    let books = [("a.xlsx", "openpyxl/hoja_personal.xlsx")];
    let mut world = super::world("personal-sheet", &books);
    assert_eq!(world.load(&excel(json!({}))).unwrap().held, []);
    assert_eq!(
        rows(&world, &["id", "_source_sheet"]),
        ["1|ana@example.com", "2|ana@example.com"]
    );
}

#[test]
fn mg_req_0461_4_only_a_column_nobody_decided_on_is_told() {
    let books = [("a.xlsx", "openpyxl/contactos.xlsx")];
    let pii = |column: &str| {
        let mut decided = excel(json!({}));
        decided.file.value["pii"] = json!({ format!("orders.{column}"): "pseudonymize" });
        decided
    };
    let declared = excel(json!({ "columns": { "Nota": "VARCHAR" } }));
    let cases = [
        ("told-other", pii("Cliente"), vec![NOTE.to_owned()]),
        ("told-pseudonym", pii("Nota"), vec![]),
        ("told-declared", declared, vec![]),
    ];
    for (name, source, notices) in cases {
        let mut world = world(name, &books);
        let secret = SecretString::from("0123456789abcdef0123456789abcdef");
        world.pii_key = Some(PiiKey::new(secret).unwrap());
        assert_eq!(world.load(&source).unwrap().notices, notices, "{name}");
    }

    // A later load tells the columns it adds.
    let mut later = world("told-later", &[("a0.xlsx", "openpyxl/ene.xlsx")]);
    later.load(&excel(json!({}))).unwrap();
    put(&later, "a.xlsx", "openpyxl/contactos.xlsx");
    assert_eq!(later.load(&excel(json!({}))).unwrap().notices, [NOTE]);
}

#[test]
fn mg_req_1031_the_cells_of_a_decided_column_are_not_shown() {
    let mut decided = excel(json!({}));
    decided.file.value["pii"] = json!({ "orders.Monto": "pseudonymize" });
    let mut world = world("decided-cells", &[("a.xlsx", "openpyxl/celdas.xlsx")]);
    let secret = SecretString::from("0123456789abcdef0123456789abcdef");
    world.pii_key = Some(PiiKey::new(secret).unwrap());
    let load = world.load(&decided).unwrap();
    assert!(
        load.notices[0].to_string().ends_with("a.xlsx, Hoja1, C4"),
        "{:?}",
        load.notices
    );
}

#[test]
fn mg_req_0461_3_a_number_that_excel_rounded_is_told() {
    let mut world = world("rounded", &[("a.xlsx", "openpyxl/largo.xlsx")]);
    let load = world.load(&excel(json!({}))).unwrap();
    let line = "column `Cuenta` holds whole numbers of more than 15 digits, which Excel had \
                already rounded: a.xlsx, Hoja1, B2";
    assert_eq!(load.notices.len(), 1);
    assert!(
        load.notices[0].to_string().starts_with(line),
        "{:?}",
        load.notices
    );
}

#[test]
fn mg_req_0454_5_a_workbook_without_rows_gives_no_column() {
    // Row 3 is the header of one, and the last row of the other.
    let books = [
        ("a.xlsx", "openpyxl/ene.xlsx"),
        ("b.xlsx", "openpyxl/titulo.xlsx"),
    ];
    let mut world = world("no-rows", &books);
    world
        .load(&excel(json!({ "header_row": 3, "sheet": "Hoja1" })))
        .unwrap();
    assert!(world.current().column_by_name("Luis").is_none());
    assert_eq!(rows(&world, &["id", "_source_file"])[0], "1|b.xlsx");
}

#[test]
fn mg_req_0461_4_a_csv_column_of_another_type_keeps_it() {
    let table = json!({
        "path": "*.csv", "format": "csv", "delimiter": ";", "decimal": ",",
    });
    let table = source(table);
    assert!(!file_options(&table, "orders").unwrap().csv.forms.is_empty());
    let mut world = world("csv-kept", &[]);
    let row = |id: usize| format!("{id};true;x;1,5\n");
    let head = "id;paid;_source_sheet;amount\n";
    let text = |last: &str| {
        let rows: String = (0..5_000).map(row).collect();
        format!("{head}{rows}{last}")
    };
    world.write("a.csv", format!("{head}{}", row(1)).as_bytes());
    world.load(&table).unwrap();
    assert_eq!(data_type(&world, "paid"), "Boolean");
    assert_eq!(rows(&world, &["_source_sheet", "amount"]), ["x|1.5"]);

    // The record is that of the file, however many rows are read at once.
    world.write("b.csv", text("9;true;x;n/d\n").as_bytes());
    let error = world.load(&table).unwrap_err();
    let cell = "b.csv, record 5001, column `amount`: \"n/d\"";
    assert!(error.to_string().contains(cell), "{error}");
}
