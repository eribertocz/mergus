//! Tests of the models of a project: each is a declaration with its code (MG-REQ-0600.2), in the
//! schema that its name says (MG-REQ-0387, MG-REQ-0389).

use mergus_project::{Layout, ModelLanguage, NameKind, ProjectError};
use mergus_sim::WrittenModel;

use crate::declared::{layout, model, problems};

/// The name and whether it is published of each model of `layout`.
fn published(layout: &Layout) -> Vec<(&str, bool)> {
    let models = layout.models.iter();
    models
        .map(|model| {
            (
                model.name.as_str(),
                mergus_project::Model::is_published(&model.name),
            )
        })
        .collect()
}

#[test]
fn mg_req_0301_comments_have_no_meaning() {
    let annotated = |code: &str| {
        let sql = format!("-- mergus: publish = false\n/* name = other */\n{code}");
        WrittenModel::sql("gold.sales.orders", &[], &["id: int32"], &sql)
    };
    let read = |model: WrittenModel| {
        let mut layout = layout(&[model.with("# stored: false")], &[]).unwrap();
        // Only the text of the code tells them apart.
        layout.models[0].declaration.with_code("");
        layout.declarations.clear();
        layout
    };
    let plain = WrittenModel::sql("gold.sales.orders", &[], &["id: int32"], "SELECT 1 AS id");
    assert_eq!(read(annotated("SELECT 1 AS id")), read(plain));
}

#[test]
fn mg_req_0600_2_a_model_is_the_code_of_its_declaration() {
    let python = WrittenModel::python("staging.clean", &[], &["id: int32"], ("f", "x = 1"));
    let read = layout(
        &[
            model("intermediate.orders").at("code/models/a"),
            python,
            WrittenModel::external("raw.sales", &["id: int32"]),
        ],
        &[
            ("code/models/README.md", "notes"),
            ("code/models/mergus.toml", ""),
        ],
    );
    let layout = read.unwrap();
    let models: Vec<_> = layout
        .models
        .iter()
        .map(|it| (it.name.as_str(), it.path.as_str(), it.language))
        .collect();
    assert_eq!(
        models,
        [
            (
                "intermediate.orders",
                "code/models/a/orders.sql",
                ModelLanguage::Sql
            ),
            (
                "staging.clean",
                "code/models/clean.py",
                ModelLanguage::Python
            ),
        ]
    );
    assert_eq!(layout.models[1].language.engine(), "polars");
    // The one of an external table is no model.
    assert_eq!(layout.declarations.len(), 3);
    assert_eq!(layout.models[0].python(), None);
    assert_eq!(layout.models[1].python().unwrap().0, "f");
}

/// MG-REQ-0600.2 and MG-REQ-0600.3: code that no declaration names is told with the one it lacks,
/// and a folder of a former form with what takes its place.
#[test]
fn mg_req_0600_3_a_file_of_a_former_form_says_the_accepted_one() {
    let found = problems(layout(
        &[model("gold.a")],
        &[
            ("code/models/gold/sales/orders.sql", "SELECT 1 AS id"),
            ("code/models/staging/clean.py", "x = 1"),
            ("code/macros/tax.sql", "CREATE MACRO tax(x) AS x"),
            ("code/functions/old.sql", "CREATE MACRO old(x) AS x"),
        ],
    ));
    let codes: Vec<_> = found.iter().map(|it| (it.code(), it.path())).collect();
    assert_eq!(
        codes,
        [
            ("MG-0662", "code/models/gold/sales/orders.sql"),
            ("MG-0662", "code/models/staging/clean.py"),
            ("MG-0662", "code/functions/old.sql"),
            ("MG-0662", "code/macros/tax.sql"),
        ]
    );
    let undeclared = found[0].to_string();
    for part in [
        "`code/models/gold/sales/orders.model.yaml`",
        "pauta: 1\nname: gold.sales.orders\ncode: {duckdb: orders.sql}\ncolumns:\n",
    ] {
        assert!(undeclared.contains(part), "{undeclared}");
    }
    // Only the folder `gold` says that schema.
    let golden = problems(layout(
        &[],
        &[("code/models/golden/a.sql", "SELECT 1 AS id")],
    ));
    let golden = golden[0].to_string();
    assert!(golden.contains("name: intermediate.a\n"), "{golden}");
    let python = found[1].to_string();
    let lines = "name: intermediate.clean\ncode: {python: clean.py}\n";
    assert!(python.contains(lines), "{python}");
    assert!(
        found[2]
            .to_string()
            .contains("only the functions of DuckDB")
    );
}

/// The code beside a declaration that is wrong is not told too: that one may name it.
#[test]
fn mg_req_0600_2_the_code_of_a_wrong_declaration_is_not_undeclared() {
    let found = problems(layout(&[model("gold.a").with("tags: 3")], &[]));
    let codes: Vec<&str> = found.iter().map(ProjectError::code).collect();
    assert_eq!(codes, ["MG-0658"]);
}

#[test]
fn mg_req_0387_3_a_schema_that_is_not_for_models_is_refused() {
    let first = |name: &str| layout(&[model(name)], &[]);
    for schema in [
        "mergus",
        "raw",
        "main",
        "temp",
        "pg_catalog",
        "information_schema",
        "Main",
    ] {
        let found = problems(first(&format!("{schema}.a")));
        assert_eq!((found[0].code(), found[0].line()), ("MG-0318", Some(2)));
        let message = found[0].to_string();
        assert!(message.contains(&format!("`{schema}`")), "{message}");
    }
    // Only the first part is kept: `sales.raw.a` is a schema like any other.
    assert!(first("sales.raw.a").is_ok());
    let external = WrittenModel::external("gold.a", &["id: int32"]);
    let found = problems(layout(&[external], &[]));
    assert_eq!(found[0].code(), "MG-0318");
    assert!(found[0].to_string().contains("`raw.a`") || found[0].to_string().contains("raw"));
}

#[test]
fn mg_req_0389_1_every_table_of_gold_is_published_and_no_other() {
    let layout = layout(
        &[
            model("gold.sales.orders"),
            model("Gold2.b"),
            model("sales.gold.c"),
            model("gold.d"),
        ],
        &[],
    )
    .unwrap();
    assert_eq!(
        published(&layout),
        [
            ("Gold2.b", false),
            ("sales.gold.c", false),
            ("gold.d", true),
            ("gold.sales.orders", true),
        ]
    );
}

#[test]
fn mg_req_0305_invalid_names_rejected_with_suggestion() {
    let found = problems(layout(
        &[],
        &[
            ("code/sources/CRM.toml", ""),
            ("code/sources/erp.toml", ""),
            ("code/seeds/Country Codes.csv", ""),
            ("code/seeds/currencies.csv", ""),
        ],
    ));
    let invalid = |kind, name: &str, path: &str, suggestion: &str| ProjectError::InvalidName {
        kind,
        name: name.to_owned(),
        path: path.to_owned(),
        suggestion: suggestion.to_owned(),
    };
    assert_eq!(
        found,
        [
            invalid(NameKind::Source, "CRM", "code/sources/CRM.toml", "crm"),
            invalid(
                NameKind::Seed,
                "Country Codes",
                "code/seeds/Country Codes.csv",
                "country_codes"
            ),
        ]
    );
    assert_eq!(found[0].code(), "MG-0302");
    assert!(found[0].to_string().contains("`crm`"));
}

#[test]
fn missing_folders_give_an_empty_layout() {
    assert_eq!(
        layout(&[], &[("code/project.toml", "")]).unwrap(),
        Layout::default()
    );
}
