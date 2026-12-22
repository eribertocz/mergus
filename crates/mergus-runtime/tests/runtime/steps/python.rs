//! A `.py` model is saved whole, and no operation on steps edits it (MG-REQ-0377.7).

use std::path::Path;

use mergus_ports::real::RealSqlParser;
use mergus_ports::{FileSystem, Python};
use mergus_project::LayoutError;
use mergus_runtime::{EditedModel, ReadPorts, edit_model_steps, save_python_model};
use mergus_sim::{SimFileSystem, SimPython};
use serde_json::json;

use super::edit::{ONE, add};
use super::{ROOT, project};

/// The path of a `.py` model, and its text.
const PYTHON: &str = "models/marts/dim_day.py";
const DAYS: &str = "# Days\r\ndef dim_day():\n    return \"SELECT 1 AS day\"  \n\n\n";

/// A project with an empty `.py` model, and a Python that reads [`DAYS`] and rejects `def (`.
fn with_python() -> (SimFileSystem, SimPython) {
    let files = project(ONE);
    files.write(&Path::new(ROOT).join(PYTHON), b"").unwrap();
    let python = SimPython::new();
    python.record(
        DAYS,
        json!({
            "version": 1, "imports": [], "calls": [],
            "functions": [{
                "name": "dim_day", "async": false, "line": 2, "column": 1, "parameters": [],
                "returns": [{"kind": "string", "value": "SELECT 1 AS day", "line": 3, "column": 5}]
            }]
        })
        .to_string(),
    );
    python.record(
        "def (",
        json!({"version": 1, "error": {"message": "invalid syntax", "line": 1, "column": 5}})
            .to_string(),
    );
    (files, python)
}

#[test]
fn mg_req_0377_7_python_model_saved_whole() {
    let ((files, python), root) = (with_python(), Path::new(ROOT));
    let parser = RealSqlParser::new();
    let ports = |python| ReadPorts {
        files: &files,
        parser: &parser,
        python,
        database: None,
    };
    let python: Option<&dyn Python> = Some(&python);
    let saved = save_python_model(&ports(python), root, "dim_day", DAYS).unwrap();
    assert_eq!(files.read(&root.join(PYTHON)).unwrap(), DAYS.as_bytes());
    assert_eq!(saved.problems, []);
    assert_eq!(saved.steps.len(), 1);
    assert_eq!(saved.steps[0].title.as_deref(), Some("Days"));
    // A text with an error is written, and the error is in the result.
    let wrong = save_python_model(&ports(python), root, "dim_day", "def (").unwrap();
    assert_eq!(files.read(&root.join(PYTHON)).unwrap(), b"def (");
    assert_eq!(
        (wrong.steps.len(), wrong.problems.len()),
        (0, 1),
        "{wrong:?}"
    );
}

#[test]
fn mg_req_0377_7_each_language_has_its_operations() {
    let ((files, python), root) = (with_python(), Path::new(ROOT));
    let parser = RealSqlParser::new();
    let ports = |python| ReadPorts {
        files: &files,
        parser: &parser,
        python,
        database: None,
    };
    let python: Option<&dyn Python> = Some(&python);
    // The step operations refuse a `.py` model and name the other one, which refuses a `.sql`.
    let edited = edit_model_steps(&ports(python), root, "dim_day", &add(None));
    let message = |result: Result<EditedModel, LayoutError>| match result {
        Err(LayoutError::Invalid(problems)) => {
            format!("{} {}", problems[0].code(), problems[0])
        }
        other => format!("{other:?}"),
    };
    let edited = message(edited);
    assert!(
        edited.starts_with("MG-0637") && edited.contains("save_python_model"),
        "{edited}"
    );
    let sql = message(save_python_model(&ports(python), root, "fact_sales", DAYS));
    assert!(
        sql.starts_with("MG-0637") && sql.contains("step by step"),
        "{sql}"
    );
    let none = message(edit_model_steps(&ports(None), root, "nothing", &add(None)));
    assert!(
        none.starts_with("MG-0637") && none.contains("no model `nothing`"),
        "{none}"
    );
}
