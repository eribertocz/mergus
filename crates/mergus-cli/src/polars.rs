//! A `.py` model of the read project mapped onto the runtime's [`PolarsWork`]: the Polars
//! steps its result reads, run in one Python child, with the schema of the result as the child
//! plans it against empty inputs (MG-REQ-0679.2).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use arrow::datatypes::SchemaRef;
use mergus_ports::{Python, ResultColumn, SqlValue};
use mergus_project::{
    InputSource, LayoutError, PythonModel, PythonStep, read_python_lib, read_python_model,
};
use mergus_runtime::{
    PolarsModel, PolarsParameter, PolarsSource, PolarsStep, PolarsWork, ReadModel, ReadProject,
};

use crate::arrow_types::schema;
use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::work::{Context, UNREPRESENTABLE};

/// The folder of the project's own Python modules.
const LIB: &str = "lib";

/// The Polars work of the `.py` `model` up to its step `step`, its result when `None`, and the
/// schema of what that step returns, planned in a fresh
/// directory under the run's scratch directory. `columns` are the described `.sql` steps and
/// `schemas` the planned `.py` ones, which its inputs are.
///
/// # Errors
///
/// Fails with [`CliError::Internal`], naming what is missing, for a model the run cannot
/// execute yet: one that reads `raw.<table>` (#316); and when a port fails.
pub(crate) fn polars_work<'a>(
    context: &Context<'a>,
    project: &ReadProject,
    (model, step): (&ReadModel, Option<&str>),
    columns: &BTreeMap<String, Vec<ResultColumn>>,
    schemas: &BTreeMap<String, SchemaRef>,
) -> Result<Result<(PolarsWork<'a>, SchemaRef), Vec<Diagnostic>>, CliError> {
    let path = &model.options.path;
    let python = context.python.ok_or_else(|| {
        CliError::Internal(format!(
            "`{path}` is a Polars step, but no Python was located"
        ))
    })?;
    let read = match python_model(context, project, python, model) {
        Ok(read) => read,
        Err(error) => return layout(error),
    };
    let steps = steps(context, project, &read, step)?;
    let mut inputs = BTreeMap::new();
    for step in &steps {
        for input in &step.parameters {
            if let PolarsSource::Input(name) = &input.source {
                match input_schema(name, columns, schemas) {
                    Ok(found) => inputs.insert(name.clone(), found),
                    Err(diagnostic) => return Ok(Err(vec![*diagnostic])),
                };
            }
        }
    }
    let work = PolarsWork {
        python,
        files: context.ports.files,
        model: PolarsModel {
            name: model.options.name.clone(),
            module: under(&project.root, path),
            lib: project.root.join(LIB),
            steps,
        },
        schemas: inputs,
    };
    match work.describe(&context.scratch.join("plan")) {
        Ok(schema) => Ok(Ok((work, schema))),
        Err(failure) => match failure.code {
            Some(code) => Ok(Err(vec![Diagnostic::of_code(code, failure.message)])),
            None => Err(CliError::Internal(failure.to_string())),
        },
    }
}

/// Reads `model` again as a `.py` model, with the project's `lib`.
pub(crate) fn python_model(
    context: &Context<'_>,
    project: &ReadProject,
    python: &dyn Python,
    model: &ReadModel,
) -> Result<PythonModel, LayoutError> {
    let files = context.ports.files;
    let lib = read_python_lib(files, &project.root, python)?;
    let known = project.known();
    let path = &model.options.path;
    read_python_model(path, model.code.as_bytes(), &known, &lib, python)
}

/// The steps the step `name` of `model`, its result when `None`, reads, directly or through
/// other steps, each after the steps it reads, in the order of their parameters; that step is
/// the last.
///
/// # Errors
///
/// Fails when `model` has no such step, or reads what a Polars step does not read yet.
pub(crate) fn steps(
    context: &Context<'_>,
    project: &ReadProject,
    model: &PythonModel,
    name: Option<&str>,
) -> Result<Vec<PolarsStep>, CliError> {
    let declared = &project.configuration.parameters;
    // MG-REQ-0695.1: the values reach the child with its inputs.
    let value = |name: &str| {
        let run = context.parameters.value(name);
        run.or_else(|| Some(declared.get(name)?.sql.clone()))
    };
    let found = match name {
        Some(name) => model.steps.iter().find(|step| step.name == name),
        None => model.result(),
    };
    let result = found.ok_or_else(|| {
        let name = name.unwrap_or(&model.name);
        CliError::Internal(format!("`{}` has no step `{name}`", model.path))
    })?;
    let mut ordered = Vec::new();
    let mut seen = BTreeSet::new();
    visit((model, &value), result, &mut seen, &mut ordered)?;
    Ok(ordered)
}

/// The names of the parameters `steps` read, of the project and of the run: an argument has the
/// name of its parameter (MG-REQ-0695).
pub(crate) fn parameters(steps: &[PolarsStep]) -> BTreeSet<String> {
    let arguments = steps.iter().flat_map(|step| &step.parameters);
    arguments
        .filter(|it| matches!(it.source, PolarsSource::Value(_)))
        .map(|it| it.name.clone())
        .collect()
}

/// The value of a parameter, by name.
type ValueOf<'a> = dyn Fn(&str) -> Option<SqlValue> + 'a;

/// Appends `step` of `model` to `ordered` after the steps it reads, with the `value` of each
/// parameter.
fn visit(
    (model, value): (&PythonModel, &ValueOf<'_>),
    step: &PythonStep,
    seen: &mut BTreeSet<String>,
    ordered: &mut Vec<PolarsStep>,
) -> Result<(), CliError> {
    if !seen.insert(step.name.clone()) {
        return Ok(());
    }
    let mut parameters = Vec::with_capacity(step.inputs.len());
    for input in &step.inputs {
        let source = match &input.source {
            InputSource::Step(name) => {
                let read = model.steps.iter().find(|found| found.name == *name);
                let read = read.ok_or_else(|| {
                    CliError::Internal(format!("`{}` has no step `{name}`", model.path))
                })?;
                visit((model, value), read, seen, ordered)?;
                PolarsSource::Step(name.clone())
            }
            InputSource::Model(name) => PolarsSource::Input(name.clone()),
            InputSource::Parameter(name) => {
                let value = value(name).ok_or_else(|| {
                    let path = &model.path;
                    CliError::Internal(format!("`{path}`: no value of `{name}`"))
                })?;
                PolarsSource::Value(value)
            }
            InputSource::Raw(table) => {
                return Err(CliError::Internal(format!(
                    "`{}` reads the raw input `raw.{table}`, which a Polars step does not read yet (#316)",
                    model.path
                )));
            }
        };
        parameters.push(PolarsParameter {
            name: input.parameter.clone(),
            source,
        });
    }
    ordered.push(PolarsStep {
        name: step.name.clone(),
        parameters,
    });
    Ok(())
}

/// The schema of the model `name`, a `.py` step planned or a `.sql` step described.
fn input_schema(
    name: &str,
    columns: &BTreeMap<String, Vec<ResultColumn>>,
    schemas: &BTreeMap<String, SchemaRef>,
) -> Result<SchemaRef, Box<Diagnostic>> {
    if let Some(found) = schemas.get(name) {
        return Ok(found.clone());
    }
    let found = columns.get(name).map(Vec::as_slice).unwrap_or_default();
    schema(found).map_err(|(column, data_type)| {
        Box::new(Diagnostic::of_code(
            UNREPRESENTABLE,
            format!(
                "model `{name}`: column `{column}` has type `{data_type}`, which a run cannot carry"
            ),
        ))
    })
}

/// `relative`, a path separated by `/`, under `root`.
fn under(root: &Path, relative: &str) -> PathBuf {
    relative
        .split('/')
        .fold(root.to_path_buf(), |path, part| path.join(part))
}

/// The diagnostics of `error`, or the failure of its port.
fn layout<T>(error: LayoutError) -> Result<Result<T, Vec<Diagnostic>>, CliError> {
    match error {
        LayoutError::Invalid(errors) => {
            Ok(Err(errors.iter().map(Diagnostic::of_project).collect()))
        }
        other => Err(CliError::Unreadable(other.to_string())),
    }
}
