//! Change classification: MG-REQ-1204.

#![cfg(test)]

use std::collections::{BTreeMap, BTreeSet};

use mergus_contracts::generated::mergus_manifest_v1::Table;
use mergus_cycle::{ChangeClass, ManifestSchema, change_classes};
use mergus_plan::{PlanModel, PlanRequest, plan, sql_code};
use mergus_ports::SqlParser as _;
use mergus_ports::real::RealSqlParser;
use mergus_sim::WrittenModel;
use serde_json::{Value, json};

use crate::run_cycle::fixture::{project, read};

/// The code a `.sql` model holding `text` enters its hashes with.
fn sql(parser: &RealSqlParser, text: &str) -> String {
    sql_code(&serde_json::from_str(&parser.parse(text).unwrap()).unwrap())
}

/// The fingerprint and the definition hash of the one model `orders` whose code is `code`.
fn hashes(code: &str) -> (String, String) {
    let model = PlanModel {
        name: "orders".to_owned(),
        model_id: "m_orders".to_owned(),
        code: code.to_owned(),
        config: BTreeMap::new(),
        inputs: BTreeMap::new(),
        published: true,
        steps: Vec::new(),
    };
    let selected = BTreeSet::from(["orders".to_owned()]);
    let planned = plan(&[model], &PlanRequest::new("0.8.0", "prod", selected)).unwrap();
    let step = &planned.document().steps[0];
    (
        step.fingerprint.clone(),
        planned.definition("orders").unwrap().to_owned(),
    )
}

/// A gold table entry named `name` holding the model whose definition hash is `definition`.
fn table(name: &str, definition: &str) -> Table {
    serde_json::from_value(json!({
        "name": name,
        "physical": format!("{name}__{definition}"),
        "definition": definition.repeat(64),
        "level": "A",
        "engine": "ducklake",
        "location": "gold",
        "encrypted": false,
        "live": false,
        "freshness": {},
        "pin": {"kind": "ducklake_snapshot", "snapshot_id": "1"},
        "quality": {"status": "passed", "passed": 0, "warned": 0, "failed": 0},
        "health": {"status": "healthy"},
    }))
    .unwrap()
}

/// A column of a `catalog_schema` relation.
fn column(name: &str, kind: &str, nullable: bool) -> Value {
    json!({
        "name": name,
        "logical_type": {"kind": kind},
        "physical_type": kind.to_uppercase(),
        "nullable": nullable,
    })
}

/// A `catalog_schema` document with one relation per entry of `relations`.
fn schema(relations: &[(&str, Vec<Value>)]) -> Value {
    let relations: Vec<Value> = relations
        .iter()
        .map(|(source, columns)| json!({"source": source, "columns": columns}))
        .collect();
    json!({"contract": "menura.catalog_schema", "relations": relations})
}

/// MG-REQ-1204.1: comments, whitespace, line ends and keyword case are form only; any other
/// change of the tree changes both hashes.
fn assert_form_only(parser: &RealSqlParser) {
    let base = sql(parser, "SELECT id, amount FROM orders\n");
    let form = sql(
        parser,
        "-- the orders\r\nselect id,\r\n       amount   /* paid */\r\n  from orders",
    );
    assert_eq!(base, form);
    assert_eq!(hashes(&base), hashes(&form));
    assert!(!base.contains("query_location"));
    // DuckDB keeps no order of the columns of an `EXCLUDE`.
    let one = sql(parser, "SELECT * EXCLUDE (id, note) FROM orders");
    let other = sql(parser, "SELECT * EXCLUDE (note, id) FROM orders");
    assert_eq!(one, other);
    assert_eq!(hashes(&one), hashes(&other));
    let changed = sql(parser, "SELECT id, amount FROM orders WHERE amount > 0\n");
    assert_ne!(hashes(&base).0, hashes(&changed).0);
    assert_ne!(hashes(&base).1, hashes(&changed).1);
}

/// MG-REQ-1204.2: a `.py` model's code is its text, CRLF turned into LF.
fn assert_python_text() {
    let python = |text: &str| {
        let orders = WrittenModel::python("gold.orders", &[], &["id: int32"], ("orders", text));
        let mut files = orders.files();
        files.push((
            "code/project.toml".to_owned(),
            "name = \"sales\"\n".to_owned(),
        ));
        let files: Vec<_> = files
            .iter()
            .map(|(at, it)| (at.as_str(), it.as_str()))
            .collect();
        read(&project(&files)).models[0].definition_code.clone()
    };
    assert_eq!(python("df = 1\r\n"), "df = 1\n");
    assert_ne!(python("df = 1\n"), python("df = 1 # one\n"));
}

/// MG-REQ-1204.3: the class of each changed table, from the older and the newer
/// `catalog_schema`.
fn classified() -> BTreeMap<String, ChangeClass> {
    let older_tables = [
        table("added", "a"),
        table("removed", "a"),
        table("retyped", "a"),
        table("nullable", "a"),
        table("required", "a"),
        table("same", "a"),
    ];
    let newer_tables = [
        table("added", "b"),
        table("removed", "b"),
        table("retyped", "b"),
        table("nullable", "b"),
        table("required", "b"),
        table("same", "a"),
    ];
    let id = || column("id", "text", false);
    let older = schema(&[
        ("added", vec![id()]),
        ("removed", vec![id(), column("amount", "float", true)]),
        ("retyped", vec![id(), column("amount", "float", true)]),
        ("nullable", vec![id()]),
        ("required", vec![id(), column("note", "text", true)]),
        ("same", vec![id()]),
    ]);
    let newer = schema(&[
        ("added", vec![id(), column("amount", "float", true)]),
        ("removed", vec![id()]),
        ("retyped", vec![id(), column("amount", "text", true)]),
        ("nullable", vec![column("id", "text", true)]),
        ("required", vec![id(), column("note", "text", false)]),
        ("same", vec![]),
    ]);
    change_classes(
        ManifestSchema {
            tables: &older_tables,
            schema: &older,
        },
        ManifestSchema {
            tables: &newer_tables,
            schema: &newer,
        },
    )
}

#[test]
fn mg_req_1204_change_classification() {
    let parser = RealSqlParser::new();
    assert_form_only(&parser);
    assert_python_text();
    let expected = BTreeMap::from([
        ("added".to_owned(), ChangeClass::Compatible),
        ("nullable".to_owned(), ChangeClass::Breaking),
        ("removed".to_owned(), ChangeClass::Breaking),
        ("required".to_owned(), ChangeClass::Compatible),
        ("retyped".to_owned(), ChangeClass::Breaking),
    ]);
    // An unchanged definition is not classified.
    assert_eq!(classified(), expected);
}
