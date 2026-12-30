//! A `.py` model of the read project mapped onto its [`PolarsWork`]: the Polars
//! steps its result reads, run in one Python child, with the schema of the result as the child
//! plans it against empty inputs (MG-REQ-0679.2).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use arrow::datatypes::SchemaRef;
use mergus_contracts::{Diagnostic, Told, text};
use mergus_load::{RunInputs, SqlCatalog};
use mergus_ports::{Python, quote_identifier, sql};
use mergus_project::{
    InputSource, LayoutError, ProjectError, PythonModel, PythonStep, ReadModel, ReadProject,
    check_result, read_python_lib, read_python_model,
};

use super::columns::{Tables, columns_of, declared};
use super::{SqlModel, WorkContext, computed, is_personal, is_raw};
use crate::{
    CycleError, PolarsModel, PolarsParameter, PolarsSource, PolarsStep, PolarsWork, SqlWork, Stop,
    project_diagnostic,
};

/// The folder of the project's own Python modules.
const LIB: &str = "code/lib";

/// The Polars work of the `.py` `model` up to its step `step`, its result when `None`, planned in
/// a fresh directory under the run's scratch directory. Its inputs are the results of `tables`,
/// and the raw tables, seeds and tables read in place of `inputs`, each read by a DuckDB segment
/// of its own; the store is resolved once into `raw`. The result of the model has its declared
/// columns, each in its type, in their order.
///
/// # Errors
///
/// Stops with the rule of Pauta that the result breaks (`T204`, `T205`). Fails with
/// [`CycleError::Internal`] when no Python was located or `model` has no such step, and when a
/// port fails.
pub(crate) fn polars_work<'a>(
    context: &WorkContext<'a>,
    project: &ReadProject,
    (model, step): (&ReadModel, Option<&str>),
    (tables, inputs): (&Tables, &RunInputs<'_>),
    raw: &mut Option<SqlCatalog>,
) -> Result<PolarsWork<'a>, Stop> {
    let path = &model.options.path;
    let python = context
        .python
        .ok_or_else(|| CycleError::Internal(text!("cycle-no-python-located", path)))?;
    let read = python_model(context, project, python, model)?;
    let steps = steps_to(&read, step)?;
    let mut work = PolarsWork {
        python,
        files: context.ports.files,
        model: PolarsModel {
            name: model.options.name.clone(),
            module: under(&project.root, path),
            lib: project.root.join(LIB),
            steps,
        },
        schemas: BTreeMap::new(),
        raw: BTreeMap::new(),
        output: None,
        personal: is_personal(project, model),
    };
    (work.schemas, work.raw) = read_by(&work.model.steps, (context, project), tables, inputs, raw)?;
    let given = work.describe(&context.scratch.join("plan"));
    let given = given.map_err(|failure| match failure.code {
        Some(code) => Stop::from(Diagnostic::of_code(code, failure.message)),
        None => CycleError::Internal(failure.text()).into(),
    })?;
    if step.is_none() {
        let faults = check_result(&model.declaration, &columns_of(&given));
        if !faults.is_empty() {
            let faults = faults.into_iter().map(ProjectError::Pauta);
            let faults = faults.map(|fault| project_diagnostic(&fault));
            return Err(Stop::Refused(faults.collect()));
        }
        work.output = Some(declared(&model.declaration)?);
    }
    Ok(work)
}

/// What Polars steps read: the schema of each input, by name, and the segment of each table of
/// raw among them.
type Read<'a> = (BTreeMap<String, SchemaRef>, BTreeMap<String, SqlWork<'a>>);

/// What `steps` read: the results of `tables`, and the tables of `inputs`. Or the diagnostic of a
/// store that cannot be used.
fn read_by<'a>(
    steps: &[PolarsStep],
    (context, project): (&WorkContext<'a>, &ReadProject),
    tables: &Tables,
    inputs: &RunInputs<'_>,
    raw: &mut Option<SqlCatalog>,
) -> Result<Read<'a>, Stop> {
    let names: BTreeSet<&String> = steps
        .iter()
        .flat_map(|step| &step.parameters)
        .filter_map(|parameter| match &parameter.source {
            PolarsSource::Input(name) => Some(name),
            _ => None,
        })
        .collect();
    let (mut schemas, mut segments) = (BTreeMap::new(), BTreeMap::new());
    for name in names {
        let schema = tables.seen(project, name)?;
        if is_raw(name) {
            // It gives the declared columns alone (MG-REQ-0388.3).
            let sql = SqlModel {
                sql: sql!("SELECT * FROM {name}", name = quote_identifier(name)),
                shaped: None,
                reads: vec![(name.clone(), name.clone())],
                path: String::new(),
                personal: false,
                output: schema.clone(),
            };
            let segment = computed(context, project, (&sql, tables), inputs, raw)?;
            let segment = SqlWork {
                path: None,
                ..segment
            };
            segments.insert(name.clone(), segment);
        }
        schemas.insert(name.clone(), schema);
    }
    Ok((schemas, segments))
}

/// Reads `model` again as a `.py` model, with the project's `lib`.
pub(crate) fn python_model(
    context: &WorkContext<'_>,
    project: &ReadProject,
    python: &dyn Python,
    model: &ReadModel,
) -> Result<PythonModel, LayoutError> {
    let files = context.ports.files;
    let lib = read_python_lib(files, &project.root, python)?;
    let path = &model.options.path;
    let code = model
        .declaration
        .code
        .iter()
        .find(|code| code.file.path == *path);
    let function = code.map_or("", |code| code.function.as_str());
    let place = (path.as_str(), function);
    read_python_model(place, model.code.as_bytes(), &model.tables(), &lib, python)
}

/// The steps the step `name` of `model`, its result when `None`, reads, directly or through
/// other steps, each after the steps it reads, in the order of their parameters; that step is
/// the last.
///
/// # Errors
///
/// Fails when `model` has no such step.
pub(crate) fn steps_to(
    model: &PythonModel,
    name: Option<&str>,
) -> Result<Vec<PolarsStep>, CycleError> {
    let result = step_of(model, name.unwrap_or(&model.name))?;
    let mut ordered = Vec::new();
    visit(model, result, &mut BTreeSet::new(), &mut ordered)?;
    Ok(ordered)
}

/// The step `name` of `model`.
fn step_of<'m>(model: &'m PythonModel, name: &str) -> Result<&'m PythonStep, CycleError> {
    let found = model.steps.iter().find(|step| step.name == name);
    found.ok_or_else(|| CycleError::Internal(text!("cycle-no-step-in", path = &model.path, name)))
}

/// Appends `step` of `model` to `ordered` after the steps it reads.
fn visit(
    model: &PythonModel,
    step: &PythonStep,
    seen: &mut BTreeSet<String>,
    ordered: &mut Vec<PolarsStep>,
) -> Result<(), CycleError> {
    if !seen.insert(step.name.clone()) {
        return Ok(());
    }
    let mut parameters = Vec::with_capacity(step.inputs.len());
    for input in &step.inputs {
        let source = match &input.source {
            InputSource::Step(name) => {
                visit(model, step_of(model, name)?, seen, ordered)?;
                PolarsSource::Step(name.clone())
            }
            InputSource::Table(name) => PolarsSource::Input(name.clone()),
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

/// `relative`, a path separated by `/`, under `root`.
fn under(root: &Path, relative: &str) -> PathBuf {
    relative
        .split('/')
        .fold(root.to_path_buf(), |path, part| path.join(part))
}
