//! A `.py` model of the read project mapped onto its [`PolarsWork`]: the Polars
//! steps its result reads, run in one Python child, with the schema of the result as the child
//! plans it against empty inputs (MG-REQ-0679.2).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use arrow::datatypes::SchemaRef;
use mergus_contracts::Diagnostic;
use mergus_load::{RAW_ALIAS, RunInputs, SqlCatalog};
use mergus_ports::{Python, ResultColumn, SqlValue, quote_qualified, sql};
use mergus_project::{
    InputSource, LayoutError, PythonModel, PythonStep, ReadModel, ReadProject, read_python_lib,
    read_python_model,
};

use super::columns::{carried, input_schema};
use super::{Found, WorkContext, attached, is_raw};
use crate::{
    CycleError, PolarsModel, PolarsParameter, PolarsSource, PolarsStep, PolarsWork, SqlWork, Stop,
};

/// The folder of the project's own Python modules.
const LIB: &str = "lib";

/// The Polars work of the `.py` `model` up to its step `step`, its result when `None`, and the
/// schema of what that step returns, planned in a fresh
/// directory under the run's scratch directory. Its inputs are the steps `found`, and the raw
/// tables, seeds and tables read in place of `inputs`, each read by a DuckDB segment of its
/// own; the raw catalog is resolved once into `raw`.
///
/// # Errors
///
/// Fails with [`CycleError::Internal`] when no Python was located or `model` has no such step,
/// and when a port fails.
pub(crate) fn polars_work<'a>(
    context: &WorkContext<'a>,
    project: &ReadProject,
    (model, step): (&ReadModel, Option<&str>),
    found: Found<'_>,
    inputs: &RunInputs<'_>,
    raw: &mut Option<SqlCatalog>,
) -> Result<(PolarsWork<'a>, SchemaRef), Stop> {
    let path = &model.options.path;
    let python = context.python.ok_or_else(|| {
        CycleError::Internal(format!(
            "`{path}` is a Polars step, but no Python was located"
        ))
    })?;
    let read = python_model(context, project, python, model)?;
    let steps = steps_to(context, project, &read, step)?;
    let (schemas, tables) = read_by(&steps, (context, project), found, inputs, raw)?;
    let work = PolarsWork {
        python,
        files: context.ports.files,
        model: PolarsModel {
            name: model.options.name.clone(),
            module: under(&project.root, path),
            lib: project.root.join(LIB),
            steps,
        },
        schemas,
        raw: tables,
    };
    match work.describe(&context.scratch.join("plan")) {
        Ok(schema) => Ok((work, schema)),
        Err(failure) => match failure.code {
            Some(code) => Err(Diagnostic::of_code(code, failure.message).into()),
            None => Err(CycleError::Internal(failure.to_string()).into()),
        },
    }
}

/// What Polars steps read: the schema of each input, by name, and the segment of each table of
/// raw among them.
type Read<'a> = (BTreeMap<String, SchemaRef>, BTreeMap<String, SqlWork<'a>>);

/// What `steps` read: the results `found`, and the tables of `inputs`. Or the diagnostic of an
/// input no run carries or of a store that cannot be used.
fn read_by<'a>(
    steps: &[PolarsStep],
    (context, project): (&WorkContext<'a>, &ReadProject),
    found: Found<'_>,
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
    let (mut schemas, mut tables) = (BTreeMap::new(), BTreeMap::new());
    for name in names {
        let schema = if is_raw(name) {
            let table = raw_table(context, project, name, found.0, inputs, raw)?;
            let schema = table.output.clone();
            tables.insert(name.clone(), table);
            schema
        } else {
            input_schema(name, found)?
        };
        schemas.insert(name.clone(), schema);
    }
    Ok((schemas, tables))
}

/// The segment that reads every column of `name`, a raw table, a seed or a table read in place,
/// of the columns `columns` gives it (MG-REQ-0614). Or the diagnostic of a column no run
/// carries, or of a store that cannot be used.
fn raw_table<'a>(
    context: &WorkContext<'a>,
    project: &ReadProject,
    name: &str,
    columns: &BTreeMap<String, Vec<ResultColumn>>,
    inputs: &RunInputs<'_>,
    raw: &mut Option<SqlCatalog>,
) -> Result<SqlWork<'a>, Stop> {
    // Raw is keyed by the lowercase name.
    let found = columns.get(&name.to_lowercase()).ok_or_else(|| {
        CycleError::Internal(format!(
            "raw has no columns of `{name}`, which a step reads"
        ))
    })?;
    let output = carried(&format!("`{name}`"), found)?;
    let read = [name.to_owned()];
    let (in_place, catalogs) = attached(context, project, &read, inputs, raw)?;
    let table = name.split_once('.').map_or(name, |(_, table)| table);
    Ok(SqlWork {
        database: context.database,
        files: context.ports.files,
        sql: sql!(
            "SELECT * FROM {table}",
            table = quote_qualified(&[RAW_ALIAS, table])
        ),
        params: Vec::new(),
        macros: Vec::new(),
        inputs: Vec::new(),
        catalogs,
        in_place,
        output,
    })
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
/// Fails when `model` has no such step.
pub(crate) fn steps_to(
    context: &WorkContext<'_>,
    project: &ReadProject,
    model: &PythonModel,
    name: Option<&str>,
) -> Result<Vec<PolarsStep>, CycleError> {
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
        CycleError::Internal(format!("`{}` has no step `{name}`", model.path))
    })?;
    let mut ordered = Vec::new();
    let mut seen = BTreeSet::new();
    visit((model, &value), result, &mut seen, &mut ordered)?;
    Ok(ordered)
}

/// The names of the parameters `steps` read, of the project and of the run: an argument has the
/// name of its parameter (MG-REQ-0695).
pub(crate) fn step_parameters(steps: &[PolarsStep]) -> BTreeSet<String> {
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
) -> Result<(), CycleError> {
    if !seen.insert(step.name.clone()) {
        return Ok(());
    }
    let mut parameters = Vec::with_capacity(step.inputs.len());
    for input in &step.inputs {
        let source = match &input.source {
            InputSource::Step(name) => {
                let read = model.steps.iter().find(|found| found.name == *name);
                let read = read.ok_or_else(|| {
                    CycleError::Internal(format!("`{}` has no step `{name}`", model.path))
                })?;
                visit((model, value), read, seen, ordered)?;
                PolarsSource::Step(name.clone())
            }
            InputSource::Model(name) => PolarsSource::Input(name.clone()),
            InputSource::Parameter(name) => {
                let value = value(name).ok_or_else(|| {
                    let path = &model.path;
                    CycleError::Internal(format!("`{path}`: no value of `{name}`"))
                })?;
                PolarsSource::Value(value)
            }
            InputSource::Raw(table) => PolarsSource::Input(format!("{RAW_ALIAS}.{table}")),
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
