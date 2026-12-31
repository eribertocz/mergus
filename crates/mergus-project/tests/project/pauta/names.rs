//! Tests of the names of tables and columns, and of the files of a new model (MG-REQ-0387,
//! MG-REQ-0608, MG-REQ-1350.1).

use std::path::Path;

use mergus_project::{
    Configuration, Declaration, LayoutError, ProjectError, called, new_model_files,
    read_configuration, suggest_table_name,
};

use super::{ROOT, declared, project};

/// The configuration of a project with the connections `sources`, each its name and its text.
#[cfg(test)]
fn configuration(
    project_toml: &str,
    sources: &[(&str, &str)],
) -> Result<Configuration, LayoutError> {
    let paths = sources
        .iter()
        .map(|(name, _)| format!("code/sources/{name}.toml"));
    let paths: Vec<String> = paths.collect();
    let mut files = vec![("code/project.toml", project_toml)];
    let texts = sources.iter().map(|(_, text)| *text);
    files.extend(paths.iter().map(String::as_str).zip(texts));
    read_configuration(&project(&files), Path::new(ROOT))
}

/// A connection whose sections are `tables`.
#[cfg(test)]
fn connection(tables: &str) -> String {
    format!("kind = \"database\"\nengine = \"duckdb\"\nlocation = \"a.duckdb\"\n{tables}")
}

/// The table of a connection is found by its name in `raw`, however it is written, and so is the
/// table of its changes.
#[test]
fn mg_req_0387_2_a_loaded_table_is_found_by_its_name() {
    let erp = connection(
        "[tables.\"Año\"]\nkey = \"id\"\n[tables.orders]\nkey = \"id\"\nname = \"sold\"\n",
    );
    let found = configuration("name = \"shop\"\n", &[("erp", &erp)]).expect("it is valid");
    let tables = found.loaded_tables();
    let names: Vec<(String, String)> = tables.iter().map(|it| (it.raw(), it.changes())).collect();
    let of = |name: &str| (format!("raw.{name}"), format!("raw.{name}__changes"));
    assert_eq!(names, [of("Año"), of("sold")]);
    assert!(tables[0].is_called("raw.AN\u{303}O") && tables[0].is_called("raw.año__CHANGES"));
    assert!(!tables[0].is_called("raw.sold") && !tables[1].is_called("raw.orders"));
    let known = found.loaded_names();
    let held = |name: &str| {
        known
            .get(name)
            .map(|(source, table)| (source.as_str(), table.as_str()))
    };
    assert_eq!(held("raw.año"), Some(("erp", "Año")));
    assert_eq!(held("raw.sold__changes"), Some(("erp", "orders")));
    assert_eq!(known.len(), 4);
}

/// Two tables that would have one name: the second says both files and the name to give it.
#[test]
fn mg_req_0387_2_two_tables_of_one_name_are_told() {
    let erp = connection("[tables.orders]\nkey = \"id\"\n");
    let shop = connection("[tables.lines]\nkey = \"id\"\n[tables.Orders]\nkey = \"id\"\n");
    let sources = [("erp", erp.as_str()), ("shop", shop.as_str())];
    let repeated = |sources: &[(&str, &str)]| {
        let found = configuration("name = \"shop\"\n", sources).expect("each file is valid");
        found.repeated_tables(&|path| {
            let name = path.strip_prefix("code/sources/")?.strip_suffix(".toml")?;
            let (_, text) = sources.iter().find(|(source, _)| *source == name)?;
            Some((*text).to_owned())
        })
    };
    let problems = repeated(&sources);
    let [problem] = problems.as_slice() else {
        panic!("{problems:?}");
    };
    assert_eq!(
        (problem.code(), problem.path(), problem.line()),
        ("MG-0317", "code/sources/shop.toml", Some(6))
    );
    let text = ProjectError::to_string(problem);
    for part in ["`erp`", "`shop`", "shop_Orders"] {
        assert!(text.contains(part), "{part} is not in {text}");
    }
    let named = shop.replace(
        "[tables.Orders]\n",
        "[tables.Orders]\nname = \"shop_orders\"\n",
    );
    let sources = [("erp", erp.as_str()), ("shop", named.as_str())];
    assert_eq!(repeated(&sources), []);
}

/// The declarations of this project say each other's names in another case; they are read as the
/// one that declares them writes them.
#[test]
fn mg_req_0608_2_a_name_is_read_as_it_is_declared() {
    let files = [
        (
            "code/sources/Año.model.yaml",
            "pauta: 1\nname: raw.Año\nexternal: true\ncolumns: {Id: int64, Día: date}\n",
        ),
        (
            "code/models/b.model.yaml",
            "pauta: 1\nname: gold.b\ninputs: {a: raw.AÑO}\ncode: {duckdb: b.sql}\n\
             columns: {Id: int64, Día: date}\nkey: [ID]\nparts: {by: [DÍA]}\n\
             checks:\n- {type: reference, columns: [id], to: {table: raw.año, columns: [ID]}}\n",
        ),
        ("code/models/b.sql", "SELECT * FROM a"),
    ];
    let (declarations, faults) = declared(&files);
    assert_eq!(faults, []);
    let own = declarations
        .iter()
        .find(|it: &&Declaration| it.name == "gold.b")
        .expect("it is there");
    assert_eq!(own.inputs[0].table, "raw.Año");
    assert_eq!(own.key, Some(vec!["Id".to_owned()]));
    assert_eq!(
        own.parts.as_ref().map(|it| it.by.clone()),
        Some(vec!["Día".to_owned()])
    );
    assert_eq!(own.checks[0].columns, ["Id"]);
    assert_eq!(
        own.checks[0].to,
        Some(("raw.Año".to_owned(), vec!["Id".to_owned()]))
    );
}

/// A person writes a name as they like.
#[test]
fn mg_req_0608_a_name_is_found_however_it_is_written() {
    let names = ["gold.orders", "raw.Año"];
    assert_eq!(called("RAW.an\u{303}o", names), Some("raw.Año"));
    assert_eq!(called("raw.ano", names), None);
}

#[test]
fn mg_req_0608_a_name_is_suggested_for_one_that_no_table_has() {
    for (given, suggested) in [
        ("two words", "two_words"),
        ("a.b/c", "a_b_c"),
        ("Año 2", "Año_2"),
        (" . ", "table"),
        (&"ñ".repeat(80), &"ñ".repeat(63)),
    ] {
        assert_eq!(suggest_table_name(given), suggested, "{given}");
    }
}

/// The files of a new model are valid as they are written, whatever its name.
#[test]
fn mg_req_1350_1_the_files_of_a_new_model_are_valid() {
    for (name, is_python, code) in [
        ("intermediate.orders", false, "code/models/orders.sql"),
        ("gold.sales.Año", true, "code/models/Año.py"),
        ("intermediate.2024-x", false, "code/models/2024-x.sql"),
        ("intermediate.-", false, "code/models/-.sql"),
    ] {
        let files = new_model_files("code/models", name, is_python);
        let files = files
            .each_ref()
            .map(|(path, text)| (path.as_str(), text.as_str()));
        let (declarations, faults) = declared(&files);
        assert_eq!(faults, [], "{name}");
        assert_eq!(declarations[0].name, name);
        assert_eq!(declarations[0].code[0].file.path, code);
        assert_eq!(declarations[0].code[0].file.text, files[1].1);
        assert_eq!(
            files[0].1.contains('"'),
            name.contains('-'),
            "{}",
            files[0].1
        );
    }
}
