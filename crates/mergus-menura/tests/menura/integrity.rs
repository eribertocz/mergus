//! MG-REQ-0236: `integrity_checks` are regenerated when the model or the schema changes,
//! detected by `model_hash` and `schema_document_id`.

use std::path::Path;
use std::sync::Mutex;

use mergus_contracts::names::MENURA_INTEGRITY_CHECKS;
use mergus_menura::{IntegrityChecks, IntegrityInputs, Menura, MenuraError};
use mergus_ports::{PortError, Process, ProcessCommand, ProcessOutput};
use mergus_sim::SimEnvironment;
use serde_json::{Value, json};

/// A Menura that prints integrity checks whose `model_hash` is the next of its answers.
struct FakeMenura {
    runs: Mutex<Vec<Vec<String>>>,
}

impl FakeMenura {
    fn runs(&self) -> Vec<Vec<String>> {
        self.runs
            .lock()
            .map(|runs| runs.clone())
            .unwrap_or_default()
    }
}

fn hash(digit: char) -> String {
    std::iter::repeat_n(digit, 64).collect()
}

fn document(run: usize) -> Value {
    json!({
        "contract": MENURA_INTEGRITY_CHECKS,
        "contract_version": "1.5.0",
        "model_hash": hash(char::from_digit(u32::try_from(run % 10).unwrap_or_default(), 10).unwrap_or('0')),
        "dialect": "duckdb",
        "checks": [],
    })
}

impl Process for FakeMenura {
    fn run(&self, command: &ProcessCommand) -> Result<ProcessOutput, PortError> {
        let count = self
            .runs
            .lock()
            .map(|mut runs| {
                runs.push(command.args.clone());
                runs.len()
            })
            .unwrap_or_default();
        Ok(ProcessOutput {
            code: Some(0),
            stdout: document(count).to_string().into_bytes(),
            stderr: Vec::new(),
        })
    }
}

fn current(
    menura: &FakeMenura,
    cached: Option<IntegrityChecks>,
    model_hash: &str,
    schema_document_id: &str,
) -> Result<IntegrityChecks, MenuraError> {
    let environment = SimEnvironment::new([("PATH", "/fake/bin")], None);
    let inputs = IntegrityInputs {
        model: Path::new("code/ossie/model.yaml"),
        catalog_schema: Path::new("schema.json"),
        model_hash,
        schema_document_id,
    };
    Menura::new(menura, &environment).integrity_checks(cached, &inputs)
}

#[test]
fn mg_req_0236_stale_integrity_checks_regenerated() {
    let menura = FakeMenura {
        runs: Mutex::new(Vec::new()),
    };
    let model = hash('a');
    let other_model = hash('b');

    let first = current(&menura, None, &model, "schema-1").unwrap();
    assert_eq!(menura.runs().len(), 1);
    assert_eq!(
        menura.runs()[0],
        [
            "integrity-checks",
            "--model",
            "code/ossie/model.yaml",
            "--catalog-schema",
            "schema.json",
            "--dialect",
            "duckdb"
        ]
    );
    assert_eq!(first.model_hash, model);
    assert_eq!(first.schema_document_id, "schema-1");

    // Same model and schema: kept, Menura is not run.
    let kept = current(&menura, Some(first.clone()), &model, "schema-1").unwrap();
    assert_eq!(kept, first);
    assert_eq!(menura.runs().len(), 1);

    // Another schema: regenerated.
    let schema_changed = current(&menura, Some(first.clone()), &model, "schema-2").unwrap();
    assert_eq!(menura.runs().len(), 2);
    assert_eq!(schema_changed.schema_document_id, "schema-2");
    assert_ne!(schema_changed.document, first.document);

    // Another model: regenerated.
    let model_changed = current(
        &menura,
        Some(schema_changed.clone()),
        &other_model,
        "schema-2",
    )
    .unwrap();
    assert_eq!(menura.runs().len(), 3);
    assert_eq!(model_changed.model_hash, other_model);
    assert_ne!(model_changed.document, schema_changed.document);
}
