//! MG-REQ-0222: a member that Mergus does not know, of a newer Menura, is ignored at any depth;
//! what it knows of the others still holds.

#![cfg(test)]

use mergus_contracts::names::{MENURA_INTEGRITY_CHECKS, MENURA_VALIDATION_REPORT};
use mergus_menura::{Document, MenuraError, read_output};
use mergus_ports::ProcessOutput;
use serde_json::{Value, json};

use super::pinned::migration_report;

/// Reads `document`, which `expected` prints.
fn read(expected: Document, document: &Value) -> Result<Value, MenuraError> {
    let output = ProcessOutput {
        code: Some(0),
        stdout: document.to_string().into_bytes(),
        stderr: Vec::new(),
    };
    read_output(expected, "validate", &output)
}

/// `document` with the member `new` in every object of it.
fn with_new_members(document: &Value) -> Value {
    match document {
        Value::Object(members) => {
            let members = members.iter();
            let mut members: serde_json::Map<String, Value> = members
                .map(|(name, value)| (name.clone(), with_new_members(value)))
                .collect();
            members.insert("new".to_owned(), json!({"any": [1, null]}));
            Value::Object(members)
        }
        Value::Array(items) => items.iter().map(with_new_members).collect(),
        other => other.clone(),
    }
}

/// A validation report with the warning of a deprecated form, and `integrity_checks` with a
/// summary.
fn documents() -> [(Document, Value); 3] {
    let hash = "0".repeat(64);
    let zone = json!({"position": 1, "logical_type": {"kind": "text"}, "binding": "time_zone"});
    let number = json!({"kind": "integer", "bits": 64, "signed": true});
    let value = json!({"position": 2, "logical_type": number, "value": 1});
    let checks = json!([{
        "check_id": "a", "kind": "summary", "target": "t", "definition_hash": hash,
        "sql": "SELECT 1", "parameters": [zone, value], "sources": ["orders"],
        "build": {"sql": "SELECT 1", "parameters": [], "columns": ["n"]},
    }]);
    [
        (Document::MigrationReport, migration_report("1.9.0")),
        (
            Document::ValidationReport,
            json!({
                "contract": MENURA_VALIDATION_REPORT, "contract_version": "1.3.0", "errors": [],
                "warnings": [{
                    "code": "W0B-01", "message": "an old form",
                    "location": {"document": "model", "pointer": "/a"}, "removal": "2.0.0",
                }],
            }),
        ),
        (
            Document::IntegrityChecks,
            json!({
                "contract": MENURA_INTEGRITY_CHECKS, "contract_version": "1.5.0",
                "model_hash": hash, "dialect": "duckdb", "checks": checks,
            }),
        ),
    ]
}

#[test]
fn mg_req_0222_unknown_menura_members_ignored() {
    for (expected, document) in documents() {
        assert_eq!(read(expected, &document).unwrap(), document);
        let newer = with_new_members(&document);
        assert!(newer != document);
        assert_eq!(read(expected, &newer).unwrap(), newer);
    }
}

/// A known member that is missing, has another type or holds a value outside its enumeration is
/// refused, also beside one that is not known.
#[test]
fn mg_req_0222_known_members_are_still_checked() {
    let [_, (report, warned), (checks, checked)] = documents();
    let changes: [(Document, &Value, &str, Option<Value>); 8] = [
        (report, &warned, "/warnings/0/message", None),
        (report, &warned, "/warnings/0/removal", Some(json!(2))),
        (
            report,
            &warned,
            "/warnings/0/location/document",
            Some(json!("other")),
        ),
        (checks, &checked, "/model_hash", None),
        (checks, &checked, "/checks/0/kind", Some(json!("other"))),
        (checks, &checked, "/checks/0/build", None),
        (
            checks,
            &checked,
            "/checks/0/parameters/0/logical_type/kind",
            Some(json!("uuid")),
        ),
        (
            checks,
            &checked,
            "/checks/0/parameters/1/logical_type/bits",
            Some(json!(7)),
        ),
    ];
    for (expected, document, pointer, value) in changes {
        let mut document = with_new_members(document);
        let (parent, name) = pointer.rsplit_once('/').unwrap();
        let parent = document
            .pointer_mut(parent)
            .unwrap()
            .as_object_mut()
            .unwrap();
        match value {
            Some(value) => parent.insert(name.to_owned(), value),
            None => parent.remove(name),
        };
        let error = read(expected, &document).unwrap_err();
        assert_eq!(error.code(), "MG-0207", "{pointer}: {error}");
    }
}
