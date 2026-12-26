//! The sheets of a workbook in raw (MG-REQ-0462).

use serde_json::json;

use super::{excel, failed, put, rows, world};

#[test]
fn mg_req_0462_sheets_of_a_workbook() {
    let books = [("2026.xlsx", "openpyxl/meses.xlsx")];
    let mut world = world("sheets", &books);
    let load = world.load(&excel(json!({})));
    let (code, message) = failed(&world, load);
    assert_eq!(code, "MG-0424");
    let lines = "`sheet = \"Enero\"`, `sheet = \"Febrero\"`";
    assert!(message.ends_with(lines), "{message}");

    // Only one: the other visible sheet with a table is told (MG-REQ-0462.5).
    let load = world.load(&excel(json!({ "sheet": "Enero" }))).unwrap();
    assert_eq!(load.rows, 2);
    let unread = [("2026.xlsx".to_owned(), "Febrero".to_owned())];
    assert_eq!(load.unread_sheets, unread);

    // Both, matched by name, in one table; the workbook is read again whole when it changes.
    let both = excel(json!({ "sheet": ["Enero", "Feb*"] }));
    put(&world, "2027.xlsx", "libreoffice/meses.xls");
    assert_eq!(world.load(&both).unwrap().rows, 3);
    let columns = [
        "id",
        "Monto",
        "Canal",
        "_source_file",
        "_source_sheet",
        "_source_row",
    ];
    assert_eq!(
        rows(&world, &columns)[..3],
        [
            "1|10||2026.xlsx|Enero|2".to_owned(),
            "1|10||2027.xlsx|Enero|2".to_owned(),
            "2|20||2026.xlsx|Enero|3".to_owned(),
        ]
    );
    assert!(rows(&world, &columns).contains(&"3|30|web|2027.xlsx|Febrero|2".to_owned()));
}

#[test]
fn mg_req_0462_3_a_file_without_a_named_sheet_fails() {
    let mut world = world("missing", &[("a.xlsx", "openpyxl/ene.xlsx")]);
    let load = world.load(&excel(json!({ "sheet": "Enero" })));
    let (code, message) = failed(&world, load);
    assert_eq!(code, "MG-0425");
    assert_eq!(message, "`a.xlsx` has no sheet `Enero`; it has `Hoja1`");
}
