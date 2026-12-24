//! MG-REQ-1035.7, MG-REQ-1036.2 and MG-REQ-1037: the PII labels of a project, with DuckDB's
//! real parser. Before stage 5 only the columns a parse names are checked; a model that is not
//! resolved is checked in stage 6 on its real columns; and the manifest lists the labels of
//! each table.

#![cfg(test)]

use std::collections::BTreeMap;

use mergus_contracts::generated::mergus_manifest_v1::{PiiColumn, PiiColumnLabelsItem};
use mergus_ports::real::RealSqlParser;
use mergus_project::{ConfigFile, Effective, ModelOptions, Origin, Publication, Setting, Source};
use mergus_publish::{PiiModel, ProjectPii};
use serde_json::{Value, json};

/// A source `erp` whose `customers` has an allowed `email` and a pseudonymized `tax_id`.
fn source() -> Source {
    let value = json!({ "kind": "database", "engine": "duckdb", "pii": {
        "customers.email": { "allow": true, "reason": "support contact" },
        "customers.tax_id": "pseudonymize",
    }});
    Source {
        name: "erp".to_owned(),
        file: ConfigFile {
            path: "sources/erp.toml".to_owned(),
            canonical: value.to_string(),
            value,
        },
    }
}

/// The options of the gold model `name` at `path`, with `pii` as its `pii` option.
fn options(name: &str, path: &str, pii: Value) -> ModelOptions {
    let setting = Setting {
        value: pii,
        origin: Origin::Default,
    };
    ModelOptions {
        name: name.to_owned(),
        path: path.to_owned(),
        publication: Publication::Gold {
            schema: "crm".to_owned(),
            table: name.to_owned(),
        },
        options: BTreeMap::from([("pii".to_owned(), Effective::Single(setting))]),
    }
}

const SQL: &str = "SELECT id, tax_id, email AS contact FROM raw.erp__customers";
const PY: &str = "def scored(customers):\n    return customers\n";

/// The labels of a resolved `.sql` model and a Python model reading the raw table, with
/// `columns` the real columns of stage 5.
fn project(
    sql_pii: Value,
    py_pii: Value,
    columns: &BTreeMap<String, Vec<String>>,
) -> Result<ProjectPii, Vec<String>> {
    let inputs = vec!["raw.erp__customers".to_owned()];
    let sql = options("customers", "models/gold/crm/customers.sql", sql_pii);
    let py = options("scored", "models/gold/crm/scored.py", py_pii);
    let models = [
        PiiModel {
            options: &sql,
            code: SQL,
            inputs: &inputs,
        },
        PiiModel {
            options: &py,
            code: PY,
            inputs: &inputs,
        },
    ];
    ProjectPii::of(&models, &[source()], &RealSqlParser::new(), columns)
        .unwrap()
        .map_err(|errors| errors.iter().map(ToString::to_string).collect())
}

fn codes<T>(errors: &[T], code: impl Fn(&T) -> &'static str) -> Vec<&'static str> {
    errors.iter().map(code).collect()
}

#[test]
fn mg_req_1035_7_unresolved_models_are_checked_in_stage6() {
    let unknown = json!({ "nothing": { "none": true, "reason": "no such column" } });
    let before = project(unknown.clone(), unknown, &BTreeMap::new()).unwrap();
    // Stage 2: only the resolved `.sql` model gets `MG-1012`.
    let errors = before.unknown_columns();
    assert_eq!(codes(&errors, |error| error.code()), ["MG-1012"]);
    assert!(errors[0].to_string().contains("model `customers`"));
    // Stage 4: only the resolved gold model is gated, on its named `contact`.
    let gate = before.gold_gate();
    assert_eq!(codes(&gate, |error| error.code), ["MG-1010"]);
    assert_eq!(gate[0].model.as_deref(), Some("customers"));
    assert!(gate[0].message.contains("`contact`"), "{}", gate[0].message);

    // Stage 6: the Python model, on its real columns, gets both.
    let columns = BTreeMap::from([("scored".to_owned(), vec!["id".to_owned()])]);
    let after = project(
        Value::Null,
        json!({ "nothing": { "none": true, "reason": "x" } }),
        &columns,
    )
    .unwrap();
    let (unknown, gate) = after.stage6_errors(&columns);
    assert_eq!(codes(&unknown, |error| error.code()), ["MG-1012"]);
    assert_eq!(codes(&gate, |error| error.code), ["MG-1010"]);
    assert_eq!(gate[0].model.as_deref(), Some("scored"));

    // With its `allow` entries, nothing blocks.
    let allow = json!({ "id": { "allow": true, "reason": "derived" } });
    let after = project(Value::Null, allow, &columns).unwrap();
    let (unknown, gate) = after.stage6_errors(&columns);
    assert!(unknown.is_empty() && gate.is_empty());

    // A malformed entry is `MG-1011` before anything else.
    let malformed = json!({ "id": { "allow": true, "reason": "" } });
    let errors = project(malformed, Value::Null, &BTreeMap::new()).unwrap_err();
    assert_eq!(errors.len(), 1);
}

#[test]
fn mg_req_1037_labels_in_manifest() {
    let columns = BTreeMap::from([(
        "scored".to_owned(),
        vec!["score".to_owned(), "id".to_owned()],
    )]);
    let allow = json!({ "contact": { "allow": true, "reason": "the CRM" } });
    let pii = project(allow, Value::Null, &columns).unwrap();
    let sql_columns = ["id", "tax_id", "contact"].map(str::to_owned);
    let member = pii.member("customers", &sql_columns).unwrap();
    let expected = [
        ("contact", PiiColumnLabelsItem::Pii),
        ("tax_id", PiiColumnLabelsItem::Pseudonymized),
    ]
    .map(|(column, label)| PiiColumn {
        column: column.to_owned(),
        labels: vec![label],
    });
    assert_eq!(member, expected, "only labelled columns, sorted by name");
    // The Python model: every real column takes `pii` (the labels of both input columns,
    // `pii` alone when a column holds both).
    let member = pii.member("scored", &columns["scored"]).unwrap();
    let names: Vec<&str> = member.iter().map(|column| column.column.as_str()).collect();
    assert_eq!(names, ["id", "score"]);
    assert!(
        member
            .iter()
            .all(|column| column.labels == [PiiColumnLabelsItem::Pii])
    );
    let labels = pii.labels("customers").unwrap();
    assert!(!labels.of("contact").is_empty());
    assert!(pii.labels("none").is_none());
    // No labelled column: the member is absent.
    assert_eq!(pii.member("customers", &["id".to_owned()]), None);
    // The member reads back as the manifest writes it.
    let json = serde_json::to_value(&expected).unwrap();
    assert_eq!(
        json,
        json!([
            { "column": "contact", "labels": ["pii"] },
            { "column": "tax_id", "labels": ["pseudonymized"] }
        ])
    );
}

#[test]
fn mg_req_0676_1_a_raw_table_named_without_its_schema_keeps_its_labels() {
    let customers = options("customers", "models/gold/crm/customers.sql", Value::Null);
    let inputs = vec!["raw.erp__customers".to_owned()];
    let bare = SQL.replace("raw.", "");
    let star = "WITH _step1 AS (SELECT * FROM erp__customers) SELECT * FROM _step1".to_owned();
    let columns = ["id", "tax_id", "contact", "email"].map(str::to_owned);
    let member = |code: &str| {
        let model = PiiModel {
            options: &customers,
            code,
            inputs: &inputs,
        };
        let parser = RealSqlParser::new();
        let labels = ProjectPii::of(&[model], &[source()], &parser, &BTreeMap::new()).unwrap();
        labels.unwrap().member("customers", &columns)
    };
    for (code, labelled) in [(bare, "contact"), (star, "email")] {
        let found = member(&code).unwrap();
        assert_eq!(found[0].column, labelled, "{code}: {found:?}");
        assert_eq!(found[0].labels, [PiiColumnLabelsItem::Pii]);
        let same = code.replace("erp__customers", "raw.erp__customers");
        assert_eq!(member(&same).unwrap(), found, "{code}");
    }
}
