//! Tests of `.py` models (MG-REQ-0611.1, MG-REQ-0612 to MG-REQ-0616, MG-REQ-0618, MG-REQ-0687, MG-REQ-0689). The trees of `fixtures/`
//! were recorded from the real `Python` port: `python_tree.py` of `mergus-ports` run on each
//! `.py` file with Python 3.

mod eager;
mod lib_modules;
mod polars_only;
mod returns;
mod row_functions;
mod steps;
mod syntax;
mod wiring;

use std::collections::BTreeMap;

use mergus_project::{
    LayoutError, ProjectError, PythonLib, PythonModel, PythonModelError, read_python_model,
};
use mergus_sim::SimPython;

/// The text and the recorded tree of the fixture `name` of `fixtures/`.
macro_rules! fixture {
    ($name:literal) => {
        (
            $name,
            include_str!(concat!("fixtures/", $name, ".py")),
            include_str!(concat!("fixtures/", $name, ".json")),
        )
    };
}
pub(crate) use fixture;

/// Every model fixture: its name, its text and the tree the real port gives for it.
const MODELS: &[(&str, &str, &str)] = &[
    fixture!("async_result"),
    fixture!("async_step"),
    fixture!("broken"),
    fixture!("eager"),
    fixture!("foreign_imports"),
    fixture!("miswired"),
    fixture!("nameless"),
    fixture!("plain"),
    fixture!("returns"),
    fixture!("row_functions"),
    fixture!("sales_by_segment"),
    fixture!("sql_steps"),
    fixture!("uses_lib"),
    fixture!("wiring"),
];

/// An interpreter that knows the tree of every fixture of `fixtures`.
fn python(fixtures: &[(&str, &str, &str)]) -> SimPython {
    let python = SimPython::new();
    for (_, text, tree) in fixtures {
        python.record(*text, *tree);
    }
    python
}

/// The inputs of the declaration of every fixture: the table of each local name.
fn inputs() -> BTreeMap<String, String> {
    let models = ["stg_orders", "fact_sales", "abc", "abd"];
    let models = models.map(|name| (name.to_owned(), format!("intermediate.{name}")));
    let raw = ["erp__orders", "erp__rates", "seed__countries"];
    let raw = raw.map(|name| (name.to_owned(), format!("raw.{name}")));
    models.into_iter().chain(raw).collect()
}

/// Reads the model fixture `name` as `code/models/<name>.py`, whose result is the function `name`, with no `lib` module.
fn read(name: &str) -> Result<PythonModel, LayoutError> {
    let found = MODELS.iter().find(|(fixture, _, _)| *fixture == name);
    assert!(found.is_some(), "no fixture `{name}`");
    let text = found.map_or("", |(_, text, _)| *text);
    let path = format!("code/models/{name}.py");
    read_python_model(
        (&path, name),
        text.as_bytes(),
        &inputs(),
        &PythonLib::default(),
        &python(MODELS),
    )
}

/// The problems of the model fixture `name`, which must not read.
fn problems(name: &str) -> Vec<PythonModelError> {
    let read = read(name);
    assert!(
        matches!(&read, Err(LayoutError::Invalid(found))
            if found.iter().all(|problem| matches!(problem, ProjectError::Python(_)))),
        "{name}: expected Python problems, got {read:?}"
    );
    let Err(LayoutError::Invalid(found)) = read else {
        return Vec::new();
    };
    found
        .into_iter()
        .filter_map(|problem| match problem {
            ProjectError::Python(problem) => Some(problem),
            _ => None,
        })
        .collect()
}

/// The code, line and message of each problem.
fn summary(problems: &[PythonModelError]) -> Vec<(&'static str, Option<usize>, String)> {
    problems
        .iter()
        .map(|problem| (problem.code(), problem.line(), problem.to_string()))
        .collect()
}
