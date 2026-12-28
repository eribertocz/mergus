//! Every step returns a Polars LazyFrame (MG-REQ-0613.2, MG-REQ-0687.1).

use mergus_contracts::{Text, text};
use mergus_ports::{PythonFunction, PythonReturn, PythonReturned, PythonSegment, PythonTree};

use super::to_usize;
use crate::PythonModelError;

/// Adds to `problems` what is wrong with the returns of the step `function` of `tree`: each
/// invalid return, a missing return, returns of both kinds (MG-REQ-0613.2), or a step whose
/// returns are SQL, at its first return (MG-REQ-0687.1).
pub(super) fn check(
    path: &str,
    function: &PythonFunction,
    tree: &PythonTree,
    problems: &mut Vec<PythonModelError>,
) {
    let problem = |line: u32, problem: Text| PythonModelError::InvalidReturn {
        path: path.to_owned(),
        step: function.name.clone(),
        line: to_usize(line),
        problem,
    };
    if function.returns.is_empty() {
        problems.push(problem(function.line, text!("project-no-return")));
        return;
    }
    let before = problems.len();
    for each in &function.returns {
        if let Some(what) = invalid(each, tree) {
            problems.push(problem(each.line, text!("project-returns-other", what)));
        }
    }
    let (Some(first), true) = (function.returns.first(), problems.len() == before) else {
        return;
    };
    let sql = is_sql(first);
    if let Some(other) = function.returns.iter().find(|each| is_sql(each) != sql) {
        let what = text!("project-returns-both");
        problems.push(problem(other.line, what));
    } else if sql {
        problems.push(PythonModelError::SqlStep {
            path: path.to_owned(),
            step: function.name.clone(),
            line: to_usize(first.line),
        });
    }
}

/// Whether `returned` is a string literal: SQL.
fn is_sql(returned: &PythonReturn) -> bool {
    matches!(returned.value, PythonReturned::String { .. })
}

/// What makes `returned` invalid, if anything (MG-REQ-0613.2).
fn invalid(returned: &PythonReturn, tree: &PythonTree) -> Option<Text> {
    match &returned.value {
        PythonReturned::String { .. } => None,
        PythonReturned::None => Some(text!("project-returns-none")),
        PythonReturned::Expression { node } => match node.as_str() {
            "JoinedStr" => Some(text!("project-f-string")),
            "BinOp" => Some(text!("project-binary-operation")),
            "Name" => Some(text!("project-bare-variable")),
            "Call" if formats_a_literal(returned.line, tree) => {
                Some(text!("project-format-literal"))
            }
            _ => None,
        },
    }
}

/// Whether a call named `format` whose receiver is a literal is on `line`.
fn formats_a_literal(line: u32, tree: &PythonTree) -> bool {
    tree.calls.iter().any(|call| {
        call.line == line
            && call.name.as_deref() == Some("format")
            && matches!(
                call.receiver.as_slice(),
                [PythonSegment::Other { node }] if node == "Constant"
            )
    })
}
