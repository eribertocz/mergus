//! The objects of a project named like a parameter (MG-REQ-0693.3).

use serde_json::Value;

use crate::{
    Configuration, KnownTables, Layout, Macros, ParameterError, ProjectError, PythonModel,
};

/// Returns one problem per model of `layout`, raw table and seed of `configuration`, step of
/// `python` and macro of `macros` named like a parameter of the project or of a run
/// (MG-REQ-0693.3), in that order. Each has the name a step reads it by: a raw table is
/// `<source>__<table>` and a seed `seed__<name>` (MG-REQ-0614).
#[must_use]
pub fn parameter_name_problems(
    layout: &Layout,
    configuration: &Configuration,
    python: &[PythonModel],
    macros: &Macros,
) -> Vec<ProjectError> {
    let known = KnownTables::new(layout, configuration);
    let mut problems = Vec::new();
    let mut check = |object: &'static str, name: String, path: &str, line: Option<usize>| {
        if known.is_parameter(&name) {
            let of_run = configuration.parameters.get(&name).is_none();
            problems.push(taken(object, name, (path, line), of_run));
        }
    };
    for model in &layout.models {
        check("model", model.name.to_lowercase(), &model.path, None);
    }
    for source in &configuration.sources {
        for table in keys(&source.file.value, "tables") {
            let current = format!("{}__{table}", source.name).to_lowercase();
            let changes = format!("{current}__changes");
            check("raw-table", current, &source.file.path, None);
            if known.resolves("", "", &changes) {
                check("raw-table", changes, &source.file.path, None);
            }
        }
    }
    for seed in keys(&configuration.project.value, "seeds") {
        let path = format!("code/seeds/{seed}.csv");
        check("seed", format!("seed__{seed}").to_lowercase(), &path, None);
    }
    for model in python {
        // The step that is the result has the name of the model, already checked.
        for step in model.steps.iter().filter(|step| step.name != model.name) {
            check("step", step.name.clone(), &model.path, Some(step.line));
        }
    }
    for found in macros.macros.values() {
        check("macro", found.name.clone(), &found.path, None);
    }
    problems
}

/// The problem of `object`, named `name` at `path` as a parameter is, one of a run or not.
fn taken(
    object: &'static str,
    name: String,
    (path, line): (&str, Option<usize>),
    of_run: bool,
) -> ProjectError {
    let path = path.to_owned();
    let error = ParameterError::NameTaken {
        path,
        line,
        object,
        name,
        of_run,
    };
    error.into()
}

/// The keys of the table `key` of `value`, when it is one.
fn keys<'a>(value: &'a Value, key: &str) -> impl Iterator<Item = &'a String> {
    let table = value.get(key).and_then(Value::as_object);
    table.into_iter().flat_map(serde_json::Map::keys)
}
