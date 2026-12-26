//! A folder of workbooks as tables (MG-REQ-0464).

#![cfg(test)]

use mergus_ports::real::RealFileSystem;
use mergus_source::{
    ExcelField, ExcelOptions, ExcelScan, FileFormat, FoundTable, KnownNames, describe_workbook,
    propose_tables,
};
use serde_json::json;

use super::{excel, put, rows, world};
use crate::files::world::{World, source};

/// The first sheet of the workbook at `path`, as a file of a folder.
fn found(world: &World, path: &str) -> FoundTable {
    let scan = ExcelScan {
        fs: &RealFileSystem,
        path: &world.location().join(path),
        relative: path,
        personal: &|_| false,
    };
    let mut keep = |names: &[String]| {
        let field = |raw: &String| ExcelField {
            raw: raw.clone(),
            read: true,
            shown: true,
        };
        names.iter().map(field).collect()
    };
    let known: Option<KnownNames<'_>> = None;
    let file = describe_workbook(scan, &ExcelOptions::default(), known, &mut keep).unwrap();
    let types = file.stats.iter().map(|stats| stats.data_type().to_owned());
    FoundTable {
        path: path.to_owned(),
        format: FileFormat::Excel,
        sheet: Some("Hoja1".to_owned()),
        columns: file.names.iter().cloned().zip(types.map(Some)).collect(),
    }
}

#[test]
fn mg_req_0464_folder_grouped_by_columns() {
    let books = [
        ("ventas/ene.xlsx", "openpyxl/ene.xlsx"),
        ("ventas/feb.xlsx", "openpyxl/feb.xlsx"),
        ("ventas/proveedores.xlsx", "openpyxl/proveedores.xlsx"),
    ];
    let mut world = world("folder", &books);
    let files = books.iter().map(|(path, _)| found(&world, path)).collect();
    let proposal = propose_tables("ventas", files);
    let names: Vec<&str> = proposal
        .tables()
        .iter()
        .map(|table| table.name.as_str())
        .collect();
    assert_eq!(names, ["ene", "proveedores"]);
    let text = proposal.source_file("data");
    let paths = "path = [\"ventas/ene.xlsx\", \"ventas/feb.xlsx\"]\n";
    assert!(text.contains(paths), "{text}");

    // The file written is an ordinary one, that a load reads.
    let sales = excel(json!({ "path": ["ventas/ene.xlsx", "ventas/feb.xlsx"] }));
    assert_eq!(world.load(&sales).unwrap().rows, 4);
    assert_eq!(rows(&world, &["id", "Canal"]), ["1|", "2|", "3|web", "4|"]);

    // One that shares no column with the table fails, named, whatever its format.
    put(&world, "ventas/mar.xlsx", "openpyxl/proveedores.xlsx");
    let error = world
        .load(&excel(json!({ "path": "ventas/[efm]*.xlsx" })))
        .unwrap_err();
    assert_eq!(error.code(), Some("MG-0428"));
    assert!(
        error
            .to_string()
            .starts_with("`ventas/mar.xlsx` shares no column"),
        "{error}"
    );
    // The table has the columns of its files, without those Mergus adds.
    assert!(!error.to_string().contains("_source"), "{error}");
}

#[test]
fn mg_req_0464_5_a_csv_file_of_another_table_fails() {
    let mut world = world("other", &[]);
    world.write("a.csv", b"id,amount\n1,10\n");
    let orders = source(json!({ "path": "*.csv", "format": "csv" }));
    world.load(&orders).unwrap();
    world.write("b.csv", b"name,phone\nx,1\n");
    let error = world.load(&orders).unwrap_err();
    assert_eq!(error.code(), Some("MG-0428"));
    assert_eq!(rows(&world, &["id"]), ["1"]);
}
