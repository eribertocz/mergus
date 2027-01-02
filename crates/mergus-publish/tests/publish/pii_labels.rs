//! MG-REQ-1035.7, MG-REQ-1036.2 and MG-REQ-1037: the PII labels of a project, with DuckDB's
//! real parser. Before stage 5 only the columns a parse names are checked; a model that is not
//! resolved is checked in stage 6 on its real columns; and the manifest lists the labels of
//! each table.

#![cfg(test)]

mod unfollowed;

use std::collections::BTreeMap;

use mergus_contracts::generated::mergus_manifest_v1::{PiiColumn, PiiColumnLabelsItem};
use mergus_ports::real::RealSqlParser;
use mergus_project::{ConfigFile, Effective, ModelOptions, Origin, Setting, Source};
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
            path: "code/sources/erp.toml".to_owned(),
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
        options: BTreeMap::from([("pii".to_owned(), Effective::Single(setting))]),
    }
}

const SQL: &str = "SELECT id, tax_id, email AS contact FROM raw.customers";
const PY: &str = "def scored(customers):\n    return customers\n";

/// The labels of a resolved `.sql` model and a Python model reading the raw table, with
/// `columns` the real columns of stage 5.
fn project(
    sql_pii: Value,
    py_pii: Value,
    columns: &BTreeMap<String, Vec<String>>,
) -> Result<ProjectPii, Vec<String>> {
    let inputs = vec!["raw.customers".to_owned()];
    let sql = options(
        "gold.crm.customers",
        "code/models/gold/crm/customers.sql",
        sql_pii,
    );
    let py = options("gold.crm.scored", "code/models/gold/crm/scored.py", py_pii);
    let models = [
        PiiModel {
            options: &sql,
            code: SQL,
            inputs: &inputs,
            tables: BTreeMap::new(),
        },
        PiiModel {
            options: &py,
            code: PY,
            inputs: &inputs,
            tables: BTreeMap::new(),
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
    assert!(errors[0].to_string().contains("model `gold.crm.customers`"));
    // Stage 4: only the resolved gold model is gated, on its named `contact`.
    let gate = before.gold_gate();
    assert_eq!(codes(&gate, |error| error.code), ["MG-1010"]);
    assert_eq!(gate[0].model.as_deref(), Some("gold.crm.customers"));
    assert!(
        gate[0].message.to_string().contains("`contact`"),
        "{}",
        gate[0].message
    );

    // Stage 6: the Python model, on its real columns, gets both.
    let columns = BTreeMap::from([("gold.crm.scored".to_owned(), vec!["id".to_owned()])]);
    let after = project(
        Value::Null,
        json!({ "nothing": { "none": true, "reason": "x" } }),
        &columns,
    )
    .unwrap();
    let (unknown, gate) = after.stage6_errors(&columns);
    assert_eq!(codes(&unknown, |error| error.code()), ["MG-1012"]);
    assert_eq!(codes(&gate, |error| error.code), ["MG-1010"]);
    assert_eq!(gate[0].model.as_deref(), Some("gold.crm.scored"));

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
        "gold.crm.scored".to_owned(),
        vec!["score".to_owned(), "id".to_owned()],
    )]);
    let allow = json!({ "contact": { "allow": true, "reason": "the CRM" } });
    let pii = project(allow, Value::Null, &columns).unwrap();
    let sql_columns = ["id", "tax_id", "contact"].map(str::to_owned);
    let member = pii.member("gold.crm.customers", &sql_columns).unwrap();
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
    let member = pii
        .member("gold.crm.scored", &columns["gold.crm.scored"])
        .unwrap();
    let names: Vec<&str> = member.iter().map(|column| column.column.as_str()).collect();
    assert_eq!(names, ["id", "score"]);
    assert!(
        member
            .iter()
            .all(|column| column.labels == [PiiColumnLabelsItem::Pii])
    );
    let labels = pii.labels("gold.crm.customers").unwrap();
    assert!(!labels.of("contact").is_empty());
    assert!(pii.labels("none").is_none());
    // No labelled column: the member is absent.
    assert_eq!(pii.member("gold.crm.customers", &["id".to_owned()]), None);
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
fn mg_req_0388_1_a_raw_table_read_by_a_local_name_keeps_its_labels() {
    let customers = options(
        "gold.crm.customers",
        "code/models/gold/crm/customers.sql",
        Value::Null,
    );
    let inputs = vec!["raw.customers".to_owned()];
    let bare = SQL.replace("raw.customers", "Clients");
    let star = "WITH _step1 AS (SELECT * FROM clients) SELECT * FROM _step1".to_owned();
    let columns = ["id", "tax_id", "contact", "email"].map(str::to_owned);
    let member = |code: &str| {
        let model = PiiModel {
            options: &customers,
            code,
            inputs: &inputs,
            tables: BTreeMap::from([("clients".to_owned(), "raw.customers".to_owned())]),
        };
        let parser = RealSqlParser::new();
        let labels = ProjectPii::of(&[model], &[source()], &parser, &BTreeMap::new()).unwrap();
        labels.unwrap().member("gold.crm.customers", &columns)
    };
    for (code, labelled) in [(bare, "contact"), (star, "email")] {
        let found = member(&code).unwrap();
        assert_eq!(found[0].column, labelled, "{code}: {found:?}");
        assert_eq!(found[0].labels, [PiiColumnLabelsItem::Pii]);
    }
}

/// The columns of a query over a join that has two of them named `email`: DuckDB names the second
/// one, which is personal, `email_1`.
const NUMBERED: [&str; 4] = ["id", "email", "email_1", "tax_id"];

/// The labels of `pairs`, that join, whose `pii` option is `pairs_pii`, and of `after`, which
/// reads it; `columns` is whether the real columns of both are known.
fn numbered(pairs_pii: Value, columns: bool) -> ProjectPii {
    let raw = ["raw.contacts", "raw.customers"].map(str::to_owned);
    let pairs = ["gold.crm.pairs".to_owned()];
    let models = [
        options(
            "gold.crm.pairs",
            "code/models/gold/crm/pairs.sql",
            pairs_pii,
        ),
        options(
            "gold.crm.after",
            "code/models/gold/crm/after.sql",
            Value::Null,
        ),
    ];
    let models = [
        PiiModel {
            options: &models[0],
            code: "SELECT * FROM (SELECT c.*, t.* EXCLUDE (id) FROM raw.contacts AS c \
                   JOIN raw.customers AS t USING (id))",
            inputs: &raw,
            tables: BTreeMap::new(),
        },
        PiiModel {
            options: &models[1],
            code: "SELECT * EXCLUDE (email) FROM pairs",
            inputs: &pairs,
            tables: [("pairs".to_owned(), pairs[0].clone())].into(),
        },
    ];
    let columns = if columns { real() } else { BTreeMap::new() };
    let parser = RealSqlParser::new();
    ProjectPii::of(&models, &[source()], &parser, &columns)
        .unwrap()
        .unwrap()
}

/// The real columns of the models of [`numbered`].
fn real() -> BTreeMap<String, Vec<String>> {
    let columns = NUMBERED.map(str::to_owned).to_vec();
    ["gold.crm.pairs", "gold.crm.after"]
        .map(|model| (model.to_owned(), columns.clone()))
        .into()
}

/// The labelled columns of `model`.
fn listed(pii: &ProjectPii, model: &str) -> Vec<String> {
    let member = pii.member(model, &real()[model]).unwrap_or_default();
    member.into_iter().map(|column| column.column).collect()
}

/// The models the gate of stage 6 stops, each for the column `email_1`.
fn gated(pii: &ProjectPii) -> Vec<String> {
    let gate = pii.stage6_errors(&real()).1;
    let fix = "write `personal_data: true` in the column `email_1` of the declaration";
    assert!(gate.iter().all(|error| error.fix == fix), "{gate:?}");
    gate.into_iter().filter_map(|error| error.model).collect()
}

#[test]
fn mg_req_1037_a_numbered_column_is_labelled_allowed_and_listed() {
    let pii = numbered(Value::Null, true);
    assert_eq!(
        listed(&pii, "gold.crm.pairs"),
        ["email", "email_1", "tax_id"]
    );
    assert_eq!(listed(&pii, "gold.crm.after"), ["email_1", "tax_id"]);
    assert_eq!(gated(&pii), ["gold.crm.after", "gold.crm.pairs"]);
    let allowed = numbered(
        json!({ "email_1": { "allow": true, "reason": "x" } }),
        false,
    );
    assert_eq!(gated(&allowed), ["gold.crm.after"]);
    // A label removed there is not back in what reads it.
    let cleared = numbered(json!({ "email_1": { "none": true, "reason": "x" } }), true);
    assert_eq!(listed(&cleared, "gold.crm.pairs"), ["email", "tax_id"]);
    assert_eq!(listed(&cleared, "gold.crm.after"), ["tax_id"]);
    assert_eq!(gated(&cleared), Vec::<String>::new());
}

/// Whether a numbered column exists is known in stage 6 only.
#[test]
fn mg_req_1035_7_an_entry_may_name_a_numbered_column() {
    let entry = |column: &str| {
        let pii = [(column.to_owned(), json!({ "allow": true, "reason": "x" }))];
        numbered(Value::Object(pii.into_iter().collect()), true)
    };
    let stage2 = |pii: &ProjectPii| codes(&pii.unknown_columns(), |error| error.code());
    let stage6 = |pii: &ProjectPii| codes(&pii.stage6_errors(&real()).0, |error| error.code());
    for (column, before, after) in [
        ("email_1", [].as_slice(), [].as_slice()),
        ("email_7", &[], &["MG-1012"]),
        ("id_1", &["MG-1012"], &[]),
        ("email_x", &["MG-1012"], &[]),
        ("email_", &["MG-1012"], &[]),
    ] {
        let pii = entry(column);
        assert_eq!(stage2(&pii), before, "{column}");
        assert_eq!(stage6(&pii), after, "{column}");
    }
}
