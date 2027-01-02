//! The examples of a model as the first step of its work, when something that decides its result
//! changed since they last passed (MG-REQ-0660.2).

use std::collections::BTreeMap;
use std::path::PathBuf;

use mergus_contracts::hash::sha256_hex;
use mergus_contracts::{Told, canonical_json, text};
use mergus_plan::StepFailure;
use mergus_project::{ReadModel, ReadProject};
use serde_json::{Value, json};

use super::super::WorkContext;
use super::super::polars::{located, python_model};
use super::{Examples, PASSED, inputs_of};
use crate::run::broken;
use crate::{ModelWork, StepContext, Stop};

/// The work of a model whose examples are tried before it is computed (MG-REQ-0660.2).
struct TriedFirst<'a> {
    examples: Examples<'a>,
    work: Box<dyn ModelWork + 'a>,
    /// The file that says which ones passed last, and what it says when these do.
    passed: (PathBuf, String),
}

/// `work`, that of `model`, after its examples when its code, its declaration or the engine changed
/// since they last passed.
///
/// # Errors
///
/// Fails as [`try_examples`] does.
pub(in crate::compute) fn tried_first<'a>(
    context: &WorkContext<'a>,
    project: &ReadProject,
    model: &ReadModel,
    work: Box<dyn ModelWork + 'a>,
) -> Result<Box<dyn ModelWork + 'a>, Stop> {
    if model.declaration.examples.is_empty() {
        return Ok(work);
    }
    let passed = context.work.join(PASSED).join(&model.options.name);
    let key = key_of(context, project, model)?;
    let last = context.ports.files.read(&passed);
    if last.is_ok_and(|last| last == key.as_bytes()) {
        return Ok(work);
    }
    Ok(match Examples::of(context, project, model)? {
        Some(examples) => Box::new(TriedFirst {
            examples,
            work,
            passed: (passed, key),
        }),
        None => work,
    })
}

impl ModelWork for TriedFirst<'_> {
    fn run(&self, context: &StepContext<'_>) -> Result<(), StepFailure> {
        self.try_examples(context)?;
        self.work.run(context)
    }

    fn try_examples(&self, context: &StepContext<'_>) -> Result<(), StepFailure> {
        let tried = self.examples.tried(context)?;
        let path = &self.examples.declaration.path;
        let failed = tried.iter().filter(|it| !it.is_met());
        let mut faults = failed.map(|it| it.fault(path));
        if let Some(first) = faults.next() {
            let failure = broken(context.model, first.rule.code(), &first);
            let message = faults.fold(failure.message, |said, fault| {
                text!("cycle-lines", said, more = fault.text())
            });
            return Err(StepFailure { message, ..failure });
        }
        // Not being able to remember that they passed only tries them again.
        let (passed, key) = &self.passed;
        let files = self.examples.files;
        let folder = passed.parent().unwrap_or(passed);
        let _ = files
            .create_dir_all(folder)
            .and_then(|()| files.write(passed, key.as_bytes()));
        Ok(())
    }
}

/// What changes when the code of `model`, its declaration, the types of what it reads or the engine
/// do.
fn key_of(
    context: &WorkContext<'_>,
    project: &ReadProject,
    model: &ReadModel,
) -> Result<String, Stop> {
    let mut lib = BTreeMap::new();
    if model.options.path.ends_with(".py") {
        let python = located(context, model)?;
        lib = python_model(context, project, python, (model, &model.tables()))?.lib_inputs;
    }
    let types = inputs_of(project, model)?
        .into_iter()
        .map(|(local, table)| {
            let columns = table.columns.iter();
            let columns = columns.map(|it| json!([it.name, it.data_type.to_string()]));
            json!([local, columns.collect::<Vec<_>>()])
        });
    let of: Value = json!({
        "mergus": env!("CARGO_PKG_VERSION"),
        "declaration": model.declaration.written(),
        "code": model.code,
        "lib": lib,
        "inputs": types.collect::<Vec<_>>(),
    });
    Ok(sha256_hex(canonical_json(&of).as_bytes()))
}
