//! MG-REQ-0232: the schema gate runs Menura `validate` on the candidate and the published
//! `catalog_schema`, and blocks on any error or any new `W0*` warning; MG-REQ-0210: it checks
//! the candidate against Menura's vendored schema first.

use std::path::Path;
use std::sync::Mutex;

use mergus_catalog::{EngineVersion, catalog_schema, document_id};
use mergus_contracts::names::MENURA_VALIDATION_REPORT;
use mergus_menura::Menura;
use mergus_plan::{Gate, GateCheck};
use mergus_ports::{PortError, Process, ProcessCommand, ProcessOutput};
use mergus_publish::{PublishedSchema, SchemaChange, SchemaGateError, schema_gate};
use mergus_sim::SimEnvironment;
use serde_json::{Value, json};

const MODEL: &str = "code/ossie/model.yaml";
const CANDIDATE: &str = "candidate.json";
const PUBLISHED: &str = "published.json";

/// A Menura that prints the report of each `catalog_schema` file it is given.
struct FakeMenura {
    candidate: Value,
    published: Value,
    runs: Mutex<Vec<Vec<String>>>,
}

impl FakeMenura {
    fn new(candidate: Value, published: Value) -> Self {
        Self {
            candidate,
            published,
            runs: Mutex::new(Vec::new()),
        }
    }

    fn runs(&self) -> Vec<Vec<String>> {
        self.runs
            .lock()
            .map(|runs| runs.clone())
            .unwrap_or_default()
    }
}

impl Process for FakeMenura {
    fn run(&self, command: &ProcessCommand) -> Result<ProcessOutput, PortError> {
        if let Ok(mut runs) = self.runs.lock() {
            runs.push(command.args.clone());
        }
        let report = if command.args.iter().any(|arg| arg == PUBLISHED) {
            &self.published
        } else {
            &self.candidate
        };
        let errors = report["errors"].as_array().map_or(0, Vec::len);
        Ok(ProcessOutput {
            code: Some(i32::from(errors > 0)),
            stdout: report.to_string().into_bytes(),
            stderr: Vec::new(),
        })
    }
}

fn entry(code: &str, pointer: &str) -> Value {
    json!({
        "code": code,
        "message": format!("{code} at {pointer}"),
        "location": {"document": "catalog_schema", "pointer": pointer},
    })
}

fn report(errors: &[Value], warnings: &[Value]) -> Value {
    json!({
        "contract": MENURA_VALIDATION_REPORT,
        "contract_version": "1.2.0",
        "errors": errors,
        "warnings": warnings,
    })
}

/// A candidate `catalog_schema` of no relation, as Mergus builds it.
#[cfg(test)]
fn candidate() -> Value {
    let id = document_id("ducklake", "prod", "1").unwrap();
    let engine = EngineVersion {
        name: "duckdb".to_owned(),
        version: "1.4.2".to_owned(),
    };
    catalog_schema(&id, &engine, &[]).document
}

fn gate_with(
    menura: &FakeMenura,
    published: PublishedSchema<'_>,
    document: &Value,
) -> Result<GateCheck, SchemaGateError> {
    let environment = SimEnvironment::new([("PATH", "/fake/bin")], None);
    let change = SchemaChange {
        model: Path::new(MODEL),
        candidate: Path::new(CANDIDATE),
        candidate_document: document,
        published,
    };
    schema_gate(&Menura::new(menura, &environment), &change)
}

fn gate(menura: &FakeMenura, published: PublishedSchema<'_>) -> Result<GateCheck, SchemaGateError> {
    gate_with(menura, published, &candidate())
}

/// The messages of the errors of `check`, each of the schema gate with `MG-0209`; `None` when
/// the gate is not checked or an error is of another gate or code.
fn blocked(check: &GateCheck) -> Option<Vec<String>> {
    match check {
        GateCheck::Checked(errors) => errors
            .iter()
            .map(|error| {
                (error.gate == Gate::SchemaGate && error.code == "MG-0209")
                    .then(|| error.message.to_string())
            })
            .collect(),
        GateCheck::NotApplicable { .. } | GateCheck::InStage6 => None,
    }
}

#[test]
fn mg_req_0232_schema_gate_blocks_new_errors_and_warnings() {
    let old = entry("W0A-01", "/relations/0");
    let other_place = entry("W0A-01", "/relations/1");
    let not_w0 = entry("W1B-02", "/relations/2");
    let error = entry("E0C-03", "/relations/3");
    let different = PublishedSchema::Different(Path::new(PUBLISHED));

    // Only warnings already in the published report, and a warning outside `W0*`: passes.
    let menura = FakeMenura::new(
        report(&[], &[old.clone(), not_w0]),
        report(&[], std::slice::from_ref(&old)),
    );
    let check = gate(&menura, different).unwrap();
    assert_eq!(blocked(&check).unwrap(), Vec::<String>::new());
    assert_eq!(
        menura.runs(),
        [
            ["validate", "--model", MODEL, "--catalog-schema", CANDIDATE],
            ["validate", "--model", MODEL, "--catalog-schema", PUBLISHED],
        ]
    );

    // A known warning at another location, and any error, block.
    let menura = FakeMenura::new(
        report(std::slice::from_ref(&error), &[old.clone(), other_place]),
        report(std::slice::from_ref(&error), std::slice::from_ref(&old)),
    );
    let messages = blocked(&gate(&menura, different).unwrap()).unwrap();
    assert_eq!(messages.len(), 2);
    assert!(messages[0].contains("E0C-03") && messages[0].contains("/relations/3"));
    assert!(messages[1].contains("W0A-01") && messages[1].contains("/relations/1"));

    // Nothing published: compared with an empty report, every error and `W0*` warning blocks.
    let menura = FakeMenura::new(
        report(std::slice::from_ref(&error), std::slice::from_ref(&old)),
        report(&[], &[]),
    );
    let check = gate(&menura, PublishedSchema::None).unwrap();
    assert_eq!(blocked(&check).unwrap().len(), 2);
    assert_eq!(menura.runs().len(), 1);

    // The schema does not change: Menura is not run.
    let menura = FakeMenura::new(report(&[error], &[]), report(&[], &[]));
    let check = gate(&menura, PublishedSchema::Same).unwrap();
    assert_eq!(blocked(&check).unwrap(), Vec::<String>::new());
    assert!(menura.runs().is_empty());
}

/// MG-REQ-0210.1: a candidate that does not match the vendored schema is refused before Menura
/// runs; MG-REQ-0210.2: one that matches goes to Menura `validate`, whose errors block.
#[test]
fn mg_req_0210_schema_gate_checks_the_candidate_before_menura() {
    let menura = FakeMenura::new(report(&[], &[]), report(&[], &[]));
    let mut invalid = candidate();
    invalid["engine"] = json!({"name": "duckdb"});
    let error = gate_with(&menura, PublishedSchema::None, &invalid).unwrap_err();
    assert!(matches!(error, SchemaGateError::InvalidCandidate { .. }));
    assert_eq!(error.code(), "MG-1304");
    assert!(menura.runs().is_empty());

    let menura = FakeMenura::new(
        report(&[entry("E0C-03", "/relations/0")], &[]),
        report(&[], &[]),
    );
    let check = gate(&menura, PublishedSchema::None).unwrap();
    assert_eq!(blocked(&check).unwrap().len(), 1);
    assert_eq!(menura.runs().len(), 1);
}
