//! MG-REQ-1035 and MG-REQ-1036: labels follow the column lineage of each model, read from the
//! tree of DuckDB's real parser, and the gold gate blocks a gold column labelled `pii`
//! without its model `allow`.

#![cfg(test)]

mod stored;

use std::collections::{BTreeMap, BTreeSet};

use mergus_plan::{ColumnLineage, column_lineage};
use mergus_ports::SqlParser;
use mergus_ports::real::RealSqlParser;
use mergus_project::{ConfigFile, Effective, ModelOptions, Origin, Publication, Setting, Source};
use mergus_security::{
    GOLD_PII, LabelModel, ModelPii, PiiLabel, PiiOptionError, TableLabels, gold_gate,
    project_labels,
};
use serde_json::{Value, json};

/// A source `erp` whose `customers` has an allowed `email`, a pseudonymized `tax_id`, a
/// blocked `phone` and a `notes` that is not personal.
fn source() -> Source {
    let value = json!({ "kind": "database", "engine": "duckdb", "pii": {
        "customers.email": { "allow": true, "reason": "support contact" },
        "customers.tax_id": { "pseudonymize": "digits" },
        "customers.phone": "block",
        "customers.notes": { "none": true, "reason": "free text without people" },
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

/// The options of the model `name`, gold when `gold`, with `pii` as its `pii` option.
fn options(name: &str, gold: bool, pii: Value) -> ModelOptions {
    let publication = if gold {
        Publication::Gold {
            schema: "crm".to_owned(),
            table: name.to_owned(),
        }
    } else {
        Publication::Intermediate
    };
    let setting = Setting {
        value: pii,
        origin: Origin::Default,
    };
    ModelOptions {
        name: name.to_owned(),
        path: format!("code/models/{name}.sql"),
        publication,
        options: BTreeMap::from([("pii".to_owned(), Effective::Single(setting))]),
    }
}

/// The lineage of `sql`, from the tree of DuckDB's parser.
fn lineage(sql: &str) -> ColumnLineage {
    let tree = RealSqlParser::new().parse(sql).unwrap();
    column_lineage(&serde_json::from_str::<Value>(&tree).unwrap())
}

/// One model of a test: name, inputs, lineage, `pii` entries and real columns.
struct Model {
    name: &'static str,
    inputs: Vec<String>,
    lineage: ColumnLineage,
    pii: ModelPii,
    columns: Option<Vec<String>>,
}

fn model(name: &'static str, inputs: &[&str], sql: &str, pii: Value) -> Model {
    Model {
        name,
        inputs: inputs.iter().map(|input| (*input).to_owned()).collect(),
        lineage: lineage(sql),
        pii: ModelPii::of(&options(name, false, pii)).unwrap(),
        columns: None,
    }
}

fn labels(models: &[Model]) -> BTreeMap<String, TableLabels> {
    let labelled: Vec<LabelModel<'_>> = models
        .iter()
        .map(|model| LabelModel {
            name: model.name,
            inputs: &model.inputs,
            lineage: &model.lineage,
            pii: &model.pii,
            columns: model.columns.as_deref(),
        })
        .collect();
    project_labels(&[source()], &labelled)
}

fn set(labels: &[PiiLabel]) -> BTreeSet<PiiLabel> {
    labels.iter().copied().collect()
}

const RAW: &str = "raw.erp__customers";

/// Through a CTE, `*` with `EXCLUDE`, a function and an alias; `email` only in `WHERE` and
/// `phone` only in `ORDER BY` pass nothing (MG-REQ-1035.2).
const STG: &str = "WITH c AS (SELECT email AS contact, * EXCLUDE (notes) FROM raw.erp__customers) \
     SELECT contact, lower(tax_id) AS tax, id FROM c WHERE email IS NOT NULL ORDER BY phone";

/// `*` passes every labelled column under its own name; a subquery and a join.
const EVERYTHING: &str = "SELECT s.*, t.tax FROM (SELECT * FROM raw.erp__customers) AS s \
     JOIN stg_customers AS t ON s.id = t.id";

/// A union takes the labels of each branch, by position.
const UNIONED: &str =
    "SELECT id AS v FROM raw.erp__customers UNION ALL SELECT tax_id FROM raw.erp__customers";

/// The labels of a chain of models over `raw.erp__customers`.
fn chain() -> BTreeMap<String, TableLabels> {
    let models = [
        model("stg_customers", &[RAW], STG, Value::Null),
        model(
            "everything",
            &[RAW, "stg_customers"],
            EVERYTHING,
            Value::Null,
        ),
        // A column of both labels takes `pii` (MG-REQ-1035.1); a `none` entry removes the
        // labels of `cleared` (MG-REQ-1035.4).
        model(
            "mixed",
            &[RAW],
            "SELECT email || tax_id AS both_labels, email AS cleared FROM raw.erp__customers",
            json!({ "cleared": { "none": true, "reason": "masked upstream" } }),
        ),
        // A column the parse does not name: every column takes every input label
        // (MG-REQ-1035.3).
        model(
            "opaque",
            &["stg_customers"],
            "SELECT upper(tax) FROM stg_customers",
            Value::Null,
        ),
        model("unioned", &[RAW], UNIONED, Value::Null),
        // A Python model, with its real columns from stage 5.
        Model {
            name: "scored",
            inputs: vec!["stg_customers".to_owned()],
            lineage: ColumnLineage::Opaque { part: None },
            pii: ModelPii::default(),
            columns: Some(vec!["score".to_owned()]),
        },
    ];
    labels(&models)
}

#[test]
fn mg_req_1035_pii_label_inherited_conservatively() {
    let (pii, pseudonymized) = (PiiLabel::Pii, PiiLabel::Pseudonymized);
    let labels = chain();

    let raw = &labels[RAW];
    assert_eq!(raw.of("email"), set(&[pii]));
    assert_eq!(raw.of("tax_id"), set(&[pseudonymized]));
    assert_eq!(raw.of("notes"), set(&[]));

    let stg = &labels["stg_customers"];
    assert!(stg.is_resolved());
    assert_eq!(stg.of("contact"), set(&[pii]));
    assert_eq!(stg.of("tax"), set(&[pseudonymized]));
    assert_eq!(stg.of("id"), set(&[]));
    let names: BTreeSet<String> = ["contact", "id", "tax"].map(str::to_owned).into();
    assert_eq!(stg.names(), &names);

    let everything = &labels["everything"];
    assert_eq!(everything.of("email"), set(&[pii]));
    assert_eq!(everything.of("tax_id"), set(&[pseudonymized]));
    assert_eq!(everything.of("tax"), set(&[pseudonymized]));
    assert_eq!(everything.of("id"), set(&[]));

    let mixed = &labels["mixed"];
    assert_eq!(mixed.of("both_labels"), set(&[pii]));
    assert_eq!(mixed.of("cleared"), set(&[]));

    let opaque = &labels["opaque"];
    assert!(!opaque.is_resolved());
    assert_eq!(opaque.of("upper(tax)"), set(&[pii]), "every input label");

    assert_eq!(labels["unioned"].of("v"), set(&[pseudonymized]));

    // A Python model, with its real columns from stage 5: each takes every input label.
    let scored = &labels["scored"];
    assert!(!scored.is_resolved());
    assert_eq!(scored.of("score"), set(&[pii]));
}

#[test]
fn mg_req_1035_5_pii_option_entries() {
    let malformed = json!({
        "a": { "none": true, "allow": true, "reason": "both" },
        "b": { "reason": "neither" },
        "c": { "allow": true, "reason": "" },
        "d": { "allow": true },
        "e": { "none": true, "reason": "fine" },
    });
    let errors = ModelPii::of(&options("m", false, malformed)).unwrap_err();
    let columns: Vec<(&str, &str)> = errors
        .iter()
        .map(|error| match error {
            PiiOptionError::Malformed { column, .. } => (error.code(), column.as_str()),
            PiiOptionError::UnknownColumn { .. } => panic!("{error}"),
        })
        .collect();
    assert_eq!(
        columns,
        [
            ("MG-1011", "a"),
            ("MG-1011", "b"),
            ("MG-1011", "c"),
            ("MG-1011", "d")
        ]
    );
    let valid = json!({ "email": { "allow": true, "reason": "contact" } });
    let pii = ModelPii::of(&options("m", true, valid)).unwrap();
    let unknown = pii.unknown("m", &["id".to_owned()]);
    assert_eq!(unknown.len(), 1);
    assert_eq!(unknown[0].code(), "MG-1012");
    assert_eq!(
        unknown[0].to_string(),
        "model `m`: the `pii` entry names the column `email`, which is not an output column of \
         the model"
    );
    assert!(pii.unknown("m", &["EMAIL".to_owned()]).is_empty());
}

#[test]
fn mg_req_1036_gold_gate_blocks_allowed_pii() {
    let sql = "SELECT email, tax_id, id FROM raw.erp__customers";
    let blocked = model("customers", &[RAW], sql, Value::Null);
    let labels = labels(&[blocked]);
    let table = &labels["customers"];
    let errors = gold_gate("customers", table, &ModelPii::default(), table.names());
    // Only `email` blocks: the pseudonymized `tax_id` passes.
    assert_eq!(errors.len(), 1);
    let error = &errors[0];
    assert_eq!(error.code, GOLD_PII);
    assert_eq!(error.code, "MG-1010");
    assert_eq!(error.model.as_deref(), Some("customers"));
    assert_eq!(
        error.fix,
        "pii = { email = { allow = true, reason = \"<why>\" } }"
    );
    assert!(
        error.message.to_string().contains("`email`"),
        "{}",
        error.message
    );

    let allowed = json!({ "email": { "allow": true, "reason": "the CRM needs it" } });
    let pii = ModelPii::of(&options("customers", true, allowed)).unwrap();
    assert!(gold_gate("customers", table, &pii, table.names()).is_empty());
}
