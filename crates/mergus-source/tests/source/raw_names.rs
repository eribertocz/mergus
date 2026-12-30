//! MG-REQ-0455: the raw name of each column of a file is its name in the file, kept as it is,
//! unless `rename` gives another or the name is taken.

use std::collections::BTreeMap;

use mergus_source::{Assigned, RawColumn, RawNames, RenameCase};

/// The columns Mergus adds to a raw table of a file source (MG-REQ-0457, MG-REQ-0512).
const RESERVED: [&str; 6] = [
    "_load_id",
    "_extracted_at",
    "_deleted",
    "_deleted_at",
    "_source_file",
    "_source_row",
];

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|name| (*name).to_owned()).collect()
}

fn column(name: &str, raw: &str) -> RawColumn {
    RawColumn {
        name: name.to_owned(),
        raw: raw.to_owned(),
    }
}

/// A table whose raw columns are `existing`, each `(raw, name it holds)`.
fn table(existing: &[(&str, &str)]) -> RawNames {
    let existing = existing
        .iter()
        .map(|(raw, name)| column(name, raw))
        .collect();
    RawNames::new(existing, &RESERVED)
}

/// Gives the names of `file` their raw names, keeps them all, and returns the raw names.
fn load(names: &mut RawNames, file: &str, fields: &[&str], rename: &[(&str, &str)]) -> Vec<String> {
    let rename: BTreeMap<String, String> = rename
        .iter()
        .map(|(from, to)| ((*from).to_owned(), (*to).to_owned()))
        .collect();
    let assigned: Vec<Assigned> = names.assign(file, &strings(fields), &rename);
    let raw = assigned.iter().map(|one| one.column.raw.clone()).collect();
    for one in assigned {
        names.keep(one);
    }
    raw
}

fn lines(names: &RawNames) -> Vec<String> {
    names.renumbered().iter().map(ToString::to_string).collect()
}

#[test]
fn mg_req_0455_raw_keeps_file_names() {
    let mut names = table(&[]);
    let raw = load(
        &mut names,
        "a.csv",
        &[
            "nombre.c",
            "Nombre Cliente",
            "nombreCliente",
            "Nombre",
            "nombre",
        ],
        &[],
    );
    assert_eq!(
        raw,
        [
            "nombre.c",
            "Nombre Cliente",
            "nombreCliente",
            "Nombre",
            "nombre_1"
        ]
    );
    assert_eq!(
        lines(&names),
        ["a.csv: nombre is stored as nombre_1, because Nombre exists"]
    );
}

/// MG-REQ-0455.1: every character of the name in the file is kept; `rename` gives another.
#[test]
fn mg_req_0455_1_names_kept_as_in_file() {
    let mut names = table(&[]);
    let fields = [
        "Fecha de alta",
        "Año",
        "2024 sales",
        "a-b.c/d",
        " x ",
        "日本",
    ];
    assert_eq!(load(&mut names, "a.csv", &fields, &[]), strings(&fields));
    let mut renamed = table(&[]);
    assert_eq!(
        load(
            &mut renamed,
            "a.csv",
            &["Fecha de alta", "id"],
            &[("Fecha de alta", "signup_date")]
        ),
        ["signup_date", "id"]
    );
    assert_eq!(
        renamed.given(),
        [column("signup_date", "signup_date"), column("id", "id")]
    );
}

/// MG-REQ-0455.2: `rename` joins two names into one raw column in every file; a target equal
/// to an existing raw column but for letter case is `MG-0419`.
#[test]
fn mg_req_0455_2_rename_joins_names() {
    let rename = [("Customer Name", "customer"), ("cliente", "customer")];
    let mut names = table(&[]);
    assert_eq!(
        load(&mut names, "a.csv", &["Customer Name"], &rename),
        ["customer"]
    );
    assert_eq!(
        load(&mut names, "b.csv", &["cliente", "id"], &rename),
        ["customer", "id"]
    );
    assert_eq!(
        names.given(),
        [column("customer", "customer"), column("id", "id")]
    );
    assert!(names.renumbered().is_empty());

    let held = table(&[("Nombre", "Nombre")]);
    let exact = BTreeMap::from([("Cliente".to_owned(), "Nombre".to_owned())]);
    assert_eq!(held.check_rename(&exact), Ok(()));
    let case = BTreeMap::from([("Cliente".to_owned(), "nombre".to_owned())]);
    let error = held.check_rename(&case).unwrap_err();
    assert_eq!(
        error,
        RenameCase {
            name: "Cliente".to_owned(),
            target: "nombre".to_owned(),
            existing: "Nombre".to_owned(),
        }
    );
    assert_eq!(error.code(), "MG-0419");
    assert_eq!(
        error.to_string(),
        "`rename` maps `Cliente` to `nombre`, which equals the raw column `Nombre` but for \
         letter case; rename it to `Nombre` exactly, or to another name"
    );
}

/// MG-REQ-0455.3: a name equal but for letter case to a raw column holding another name, to a
/// name earlier in its file or to a column Mergus adds is stored as `<name>_<n>`, the
/// smallest free `n`; an empty name is read as `column<p>`; raw columns that exist come
/// first, then files in order, each in field order.
#[test]
fn mg_req_0455_3_taken_names_numbered() {
    let mut names = table(&[("Nombre", "Nombre"), ("nombre_1", "nombre_1")]);
    assert_eq!(
        load(
            &mut names,
            "a.csv",
            &["nombre", "NOMBRE", "_LOAD_ID", "", "x", ""],
            &[]
        ),
        [
            "nombre_2",
            "NOMBRE_3",
            "_LOAD_ID_1",
            "column3",
            "x",
            "column5"
        ]
    );
    assert_eq!(load(&mut names, "b.csv", &["X"], &[]), ["X_1"]);
    assert_eq!(
        lines(&names),
        [
            "a.csv: nombre is stored as nombre_2, because Nombre exists",
            "a.csv: NOMBRE is stored as NOMBRE_3, because Nombre exists",
            "a.csv: _LOAD_ID is stored as _LOAD_ID_1, because _load_id exists",
            "b.csv: X is stored as X_1, because x exists",
        ]
    );
    // A name used earlier in the same file is taken, even when exactly equal.
    let mut twice = table(&[]);
    assert_eq!(
        load(&mut twice, "c.csv", &["a", "a", "A"], &[]),
        ["a", "a_1", "A_2"]
    );
}

/// MG-REQ-0455.4: a raw name once given is held: the same exact name lands in the same raw
/// column in a later file or load; the raw columns a load adds are its `mergus.raw_columns`.
#[test]
fn mg_req_0455_4_raw_names_held() {
    let mut first = table(&[]);
    assert_eq!(
        load(&mut first, "a.csv", &["Nombre", "nombre"], &[]),
        ["Nombre", "nombre_1"]
    );
    assert_eq!(
        first.given(),
        [column("Nombre", "Nombre"), column("nombre", "nombre_1")]
    );
    assert_eq!(load(&mut first, "b.csv", &["nombre"], &[]), ["nombre_1"]);
    // A later load knows `nombre_1` holds `nombre` by `mergus.raw_columns`.
    let mut later = table(&[("Nombre", "Nombre"), ("nombre_1", "nombre")]);
    assert_eq!(
        load(&mut later, "c.csv", &["nombre", "Nombre"], &[]),
        ["nombre_1", "Nombre"]
    );
    assert!(later.given().is_empty());
    assert!(later.renumbered().is_empty());
    // A raw name with no row holds its own name.
    let mut own = table(&[("Nombre", "Nombre"), ("nombre_1", "nombre_1")]);
    assert_eq!(load(&mut own, "d.csv", &["nombre_1"], &[]), ["nombre_1"]);
}

/// MG-REQ-0463.1: the header of a later file is found by the names the table holds.
#[test]
fn mg_req_0455_the_columns_of_a_table_are_those_it_held_and_those_kept() {
    let mut names = table(&[("id", "id")]);
    load(&mut names, "a.csv", &["id", "amount"], &[]);
    assert_eq!(
        names.columns(),
        [column("id", "id"), column("amount", "amount")]
    );
}
