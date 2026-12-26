//! A folder of files grouped into tables by their columns (MG-REQ-0464).

#![cfg(test)]

use mergus_source::{
    ChangeRefused, FileFormat, FolderProposal, FoundTable, Presence, propose_tables,
};

/// A file at `path` with the columns `columns`, each as `name TYPE`; the path of a sheet ends in
/// `#<sheet>`.
fn file(path: &str, columns: &[&str]) -> FoundTable {
    let (path, sheet) = match path.split_once('#') {
        Some((path, sheet)) => (path, Some(sheet.to_owned())),
        None => (path, None),
    };
    let format = if path.ends_with(".csv") {
        FileFormat::Csv
    } else {
        FileFormat::Excel
    };
    let typed = |column: &&str| {
        let (name, data_type) = column.rsplit_once(' ').unwrap();
        (
            name.to_owned(),
            (data_type != "-").then(|| data_type.to_owned()),
        )
    };
    FoundTable {
        path: path.to_owned(),
        format,
        sheet,
        columns: columns.iter().map(typed).collect(),
    }
}

/// Each table as its name and its files.
fn tables(proposal: &FolderProposal) -> Vec<(String, Vec<String>)> {
    let path = |place: &usize| {
        let file = &proposal.files()[*place];
        let sheet = file.sheet.as_ref().map(|sheet| format!("#{sheet}"));
        format!("{}{}", file.path, sheet.unwrap_or_default())
    };
    let of = proposal.tables().iter();
    of.map(|table| (table.name.clone(), table.files.iter().map(path).collect()))
        .collect()
}

/// `(name, files)` as [`tables`] gives them.
fn table(name: &str, files: &[&str]) -> (String, Vec<String>) {
    let files = files.iter().map(|file| (*file).to_owned()).collect();
    (name.to_owned(), files)
}

const SALES: [&str; 3] = ["id BIGINT", "Fecha DATE", "Monto DOUBLE"];

#[test]
fn mg_req_0464_1_files_join_by_half_of_their_names() {
    let files = vec![
        file("ventas_ene.xlsx", &SALES),
        file(
            "ventas_feb.xlsx",
            &["ID BIGINT", "FECHA DATE", " monto  DOUBLE", "Canal VARCHAR"],
        ),
        // Two of the four names that both have together.
        file("ventas_mar.xlsx", &["id BIGINT", "Fecha DATE"]),
        // One of five.
        file("proveedores.xlsx", &["id BIGINT", "Telefono VARCHAR"]),
        // The same columns in another format: `format` is one for each table.
        file("ventas_abr.csv", &SALES),
        file("vacio.xlsx", &[]),
        file("vacio_2.xlsx", &[]),
        // One of the three names that both have together.
        file("zonas.xlsx", &["Zona VARCHAR", "Telefono VARCHAR"]),
    ];
    let expected = [
        table("proveedores", &["proveedores.xlsx"]),
        table("vacio", &["vacio.xlsx"]),
        table("vacio_2", &["vacio_2.xlsx"]),
        table("ventas_abr", &["ventas_abr.csv"]),
        table(
            "ventas",
            &["ventas_ene.xlsx", "ventas_feb.xlsx", "ventas_mar.xlsx"],
        ),
        table("zonas", &["zonas.xlsx"]),
    ];
    assert_eq!(
        tables(&propose_tables("Datos 2026", files.clone())),
        expected
    );
    let mut turned = files;
    turned.reverse();
    assert_eq!(tables(&propose_tables("Datos 2026", turned)), expected);
}

#[test]
fn mg_req_0464_2_the_names_of_the_tables() {
    let one = vec![file("ene.csv", &SALES), file("feb.csv", &SALES)];
    let one = propose_tables("Datos Año 2026", one);
    assert_eq!(tables(&one)[0].0, "datos_ano_2026");
    let two = propose_tables(
        "Datos",
        vec![
            file("ene.csv", &SALES),
            file("feb.csv", &SALES),
            file("x/ene.csv", &["Zona VARCHAR"]),
        ],
    );
    // `ene` and `feb` share one letter, which names nothing.
    let names: Vec<String> = tables(&two).into_iter().map(|(name, _)| name).collect();
    assert_eq!(names, ["ene", "ene_2"]);
    // A name taken is cut to make room for its number.
    let long = format!("{}.csv", "a".repeat(80));
    let two = propose_tables(
        "Datos",
        vec![
            file(&long, &SALES),
            file(&format!("x/{long}"), &["Zona VARCHAR"]),
        ],
    );
    let names: Vec<String> = tables(&two).into_iter().map(|(name, _)| name).collect();
    assert_eq!(names, ["a".repeat(63), format!("{}_2", "a".repeat(61))]);
}

#[test]
fn mg_req_0464_3_the_matrix_and_its_changes() {
    let mut proposal = propose_tables(
        "ventas",
        vec![
            file("a.xlsx", &["id BIGINT", "Monto BIGINT", "Nota -"]),
            file("b.xlsx", &["id BIGINT", "Monto DOUBLE"]),
            file("c.xlsx", &["id VARCHAR", "Monto BIGINT", "Nota VARCHAR"]),
            file("d.xlsx", &["Zona VARCHAR"]),
            file("e.csv", &["Zona VARCHAR"]),
        ],
    );
    use Presence::{Absent, Present, Unfit};
    let matrix = proposal.columns(0);
    let cells = |name: &str| matrix.iter().find(|column| column.name == name).unwrap();
    let names: Vec<&str> = matrix.iter().map(|column| column.name.as_str()).collect();
    assert_eq!(names, ["id", "Monto", "Nota"]);
    assert_eq!(cells("id").files, [Present, Present, Unfit]);
    assert_eq!(cells("id").data_type.as_deref(), Some("BIGINT"));
    assert_eq!(cells("Monto").files, [Present, Present, Present]);
    assert_eq!(cells("Monto").data_type.as_deref(), Some("DOUBLE"));
    assert_eq!(cells("Nota").files, [Present, Absent, Present]);
    assert_eq!(proposal.columns(9), []);
    // The type is that of most files, not of the first.
    let types = ["n VARCHAR", "n BIGINT", "n BIGINT"];
    let files = ["a.xlsx", "b.xlsx", "c.xlsx"].iter().zip(types);
    let files = files.map(|(path, column)| file(path, &[column])).collect();
    let most = propose_tables("most", files).columns(0);
    assert_eq!(most[0].data_type.as_deref(), Some("BIGINT"));

    assert_eq!(proposal.split(0, &[2]), Ok(3));
    assert_eq!(tables(&proposal)[3], table("c", &["c.xlsx"]));
    assert_eq!(proposal.split(0, &[0, 1]), Err(ChangeRefused::Empty));
    assert_eq!(proposal.split(0, &[3]), Err(ChangeRefused::Unknown));
    assert_eq!(proposal.move_file(4, 0), Err(ChangeRefused::Formats));
    assert_eq!(proposal.join(0, 2), Err(ChangeRefused::Formats));
    // `d.xlsx` was alone in its table, which goes.
    assert_eq!(proposal.move_file(3, 0), Ok(()));
    assert_eq!(proposal.tables().len(), 3);
    assert_eq!(proposal.join(0, 2), Ok(()));
    assert_eq!(
        tables(&proposal)[0].1,
        ["a.xlsx", "b.xlsx", "c.xlsx", "d.xlsx"]
    );
    assert_eq!(proposal.join(0, 0), Err(ChangeRefused::Unknown));
}

#[test]
fn mg_req_0464_4_and_5_an_ordinary_source_file_is_written() {
    let proposal = propose_tables(
        "libros",
        vec![
            file("a.xlsx#Enero", &SALES),
            file(
                "a.xlsx#Febrero",
                &["id BIGINT", "Fecha DATE", "MONTO  DOUBLE"],
            ),
            file("a.xlsx#Zonas", &["Zona VARCHAR", "Pais VARCHAR"]),
            file("b.xlsx#Enero", &SALES),
            file("csv/x[1].csv", &["n BIGINT", "N BIGINT"]),
            file("csv/y.csv", &["otra BIGINT"]),
        ],
    );
    let expected = r#"kind = "files"
location = "datos"

[tables.a]
path = "*.xlsx"
format = "excel"
sheet = ["Enero", "[F]ebrero"]

[tables.a.rename]
"MONTO " = "Monto"

[tables.a_2]
path = "a.xlsx"
format = "excel"
sheet = "Zonas"

[tables.x_1]
path = "csv/x[[]1].csv"
format = "csv"

[tables.y]
path = "csv/y.csv"
format = "csv"
"#;
    assert_eq!(proposal.source_file("datos"), expected);
}

#[test]
fn mg_req_0464_4_a_source_file_loses_no_column_and_no_sheet() {
    // `N` is a column of its own in one file: renamed, it would be lost.
    let twice = propose_tables(
        "libros",
        vec![
            file("a.csv", &["n BIGINT", "N BIGINT"]),
            file("b.csv", &["N BIGINT"]),
        ],
    );
    assert_eq!(twice.tables().len(), 1);
    let text = twice.source_file("datos");
    assert!(!text.contains("rename"), "{text}");

    // A sheet whose name is a glob matches itself alone.
    let globbed = propose_tables(
        "libros",
        vec![
            file("a.xlsx#Enero", &SALES),
            file("a.xlsx#Feb*", &SALES),
            file("b.xlsx#Enero", &SALES),
        ],
    );
    let text = globbed.source_file("datos");
    assert!(text.contains("sheet = [\"Enero\", \"Feb[*]\"]\n"), "{text}");
}
