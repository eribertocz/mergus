//! Tests of what the whole project says of its tables: the ones it makes, the ones it reads, and
//! what changes with the name of one (MG-REQ-0387, MG-REQ-0390, MG-REQ-0600).

use std::path::Path;

use mergus_project::{
    Fault, ModelOptions, ProjectError, ReadModel, ReadProject, Rule, Seeds, read_configuration,
    read_layout, read_model_options,
};
use mergus_sim::{SimFileSystem, WrittenModel};

use crate::declared::{ROOT, project};

const SHOP: &str = "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"a.duckdb\"\n\
                    [tables.orders]\nkey = \"id\"\n[tables.lines]\nkey = \"id\"\n";

/// The models of the project of these tests.
fn models() -> [WrittenModel; 5] {
    let id = &["id: int64"];
    [
        WrittenModel::external("raw.orders", id),
        WrittenModel::external("raw.ORDERS__changes", id).at("code/sources/changes"),
        WrittenModel::external("raw.seed__countries", id),
        WrittenModel::sql(
            "intermediate.clean",
            &["o: raw.orders"],
            id,
            "SELECT id FROM o",
        ),
        WrittenModel::sql(
            "gold.sold",
            &["c: intermediate.clean", "o: raw.orders"],
            id,
            "SELECT id FROM c JOIN o USING (id)",
        ),
    ]
}

/// The files of a project of `models` that loads `raw.orders` and `raw.lines`.
#[cfg(test)]
fn files(models: &[WrittenModel]) -> SimFileSystem {
    let seeds = "name = \"shop\"\n[seeds.countries]\ncolumns = { id = \"BIGINT\" }\n";
    let more = [
        ("code/project.toml", seeds),
        ("code/sources/shop.toml", SHOP),
    ];
    project(models, &more)
}

/// MG-REQ-0387: an external table is one that a connection loads, its changes or a seed.
#[test]
fn mg_req_0387_an_external_table_is_one_that_is_loaded() {
    let root = Path::new(ROOT);
    let missing = WrittenModel::external("raw.line", &["id: int64"]).at("code/sources/more");
    let all: Vec<_> = models().into_iter().chain([missing]).collect();
    let files = files(&all);
    let configuration = read_configuration(&files, root).unwrap();
    let mut made = configuration.raw_tables();
    made.sort_unstable();
    let known = [
        "lines",
        "lines__changes",
        "orders",
        "orders__changes",
        "seed__countries",
    ];
    assert_eq!(made, known.map(|table| format!("raw.{table}")));
    let layout = read_layout(&files, root).unwrap();
    let wrong = configuration.unloaded(&layout.declarations);
    let [wrong] = wrong.as_slice() else {
        panic!("{wrong:?}");
    };
    assert_eq!(
        (
            wrong.rule().as_deref(),
            wrong.path(),
            wrong.line(),
            wrong.column()
        ),
        (
            Some("T217"),
            "code/sources/more/line.model.yaml",
            Some(2),
            None
        )
    );
    let said = wrong.to_string();
    assert!(said.contains("`raw.lines`"), "{said}");
}

/// The model `name` of the project as the reader of a run gives it.
#[cfg(test)]
fn read(name: &str) -> (ReadProject, ReadModel) {
    let root = Path::new(ROOT);
    let files = files(&models());
    let layout = read_layout(&files, root).unwrap();
    let configuration = read_configuration(&files, root).unwrap();
    let options = read_model_options(&files, root, &layout).unwrap();
    let own = |it: &ModelOptions| it.name == name;
    let declaration = layout.declarations.iter().find(|it| it.name == name);
    let model = ReadModel {
        options: options.into_iter().find(own).unwrap(),
        declaration: declaration.unwrap().clone(),
        identifier: mergus_project::Identifier::parse("mdl_aaaaaaaaaaaaaaaa").unwrap(),
        code: String::new(),
        query: None,
        definition_code: String::new(),
        tests: Vec::new(),
        inputs: Vec::new(),
    };
    let project = ReadProject {
        root: root.to_owned(),
        layout,
        configuration,
        models: vec![model.clone()],
        seeds: Seeds::default(),
        python_read: true,
        warnings: Vec::new(),
    };
    (project, model)
}

/// MG-REQ-0388: a model reads each table by a name of its own, and so does each step of its code.
#[test]
fn mg_req_0388_a_model_and_its_steps_have_their_inputs() {
    let (project, sold) = read("gold.sold");
    let tables: Vec<_> = sold.tables().into_iter().collect();
    let named = |local: &str, table: &str| (local.to_owned(), table.to_owned());
    assert_eq!(
        tables,
        [named("c", "intermediate.clean"), named("o", "raw.orders")]
    );
    assert_eq!(project.declaration("gold.sold"), Some(&sold.declaration));
    assert_eq!(project.declaration("gold.other"), None);
    let mut inputs = sold.declaration.inputs.clone();
    inputs.truncate(1);
    let step = sold.declaration.of_step("part", inputs.clone());
    assert_eq!((step.name.as_str(), &step.inputs), ("part", &inputs));
    assert_eq!(step.columns, sold.declaration.columns);
    // MG-REQ-0389.1.
    assert!(sold.options.is_published());
    assert!(!read("intermediate.clean").1.options.is_published());
}

/// MG-REQ-0600.4: what is wrong in a model says its rule and its place.
#[test]
fn mg_req_0600_4_a_fault_says_its_rule_and_its_place() {
    let fault = ProjectError::Pauta(Fault {
        rule: Rule::T203,
        path: "code/models/a.sql".to_owned(),
        line: Some(3),
        column: Some(7),
        detail: mergus_contracts::Text::verbatim("wrong"),
    });
    assert_eq!(fault.rule().as_deref(), Some("T203"));
    assert_eq!((fault.line(), fault.column()), (Some(3), Some(7)));
}
