//! Change classification: MG-REQ-1204.3.

use std::collections::BTreeMap;

use mergus_contracts::generated::mergus_manifest_v1::Table;
use mergus_upkeep::{ChangeClass, ManifestSchema, change_classes};
use serde_json::{Value, json};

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
