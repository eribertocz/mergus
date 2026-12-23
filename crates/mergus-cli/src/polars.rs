//! A `.py` model of the read project mapped onto the runtime's [`PolarsWork`]: the Polars
//! steps its result reads, run in one Python child, with the schema of the result as the child
//! plans it against empty inputs (MG-REQ-0679.2).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use arrow::datatypes::SchemaRef;
use mergus_cycle::{PolarsModel, PolarsParameter, PolarsSource, PolarsStep, PolarsWork, SqlWork};
use mergus_load::{RAW_ALIAS, RunInputs, SqlCatalog};
use mergus_ports::{Python, ResultColumn, SqlValue, quote_identifier};
use mergus_project::{
    InputSource, LayoutError, PythonModel, PythonStep, ReadModel, ReadProject, read_python_lib,
    read_python_model,
};

use crate::arrow_types::schema;
use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::work::{Context, Found, attached, is_raw, uncarried};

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
/// Fails with [`CliError::Internal`] when no Python was located or `model` has no such step,
/// and when a port fails.
pub(crate) fn polars_work<'a>(
    context: &Context<'a>,
    project: &ReadProject,
    (model, step): (&ReadModel, Option<&str>),
    found: Found<'_>,
    inputs: &RunInputs<'_>,
    raw: &mut Option<SqlCatalog>,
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
    let (schemas, tables) = match read_by(&steps, (context, project), found, inputs, raw)? {
        Ok(read) => read,
        Err(diagnostic) => return Ok(Err(vec![*diagnostic])),
    };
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
        Ok(schema) => Ok(Ok((work, schema))),
        Err(failure) => match failure.code {
            Some(code) => Ok(Err(vec![Diagnostic::of_code(code, failure.message)])),
            None => Err(CliError::Internal(failure.to_string())),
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
    (context, project): (&Context<'a>, &ReadProject),
    found: Found<'_>,
    inputs: &RunInputs<'_>,
    raw: &mut Option<SqlCatalog>,
) -> Result<Result<Read<'a>, Box<Diagnostic>>, CliError> {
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
            let table = match raw_table(context, project, name, found.0, inputs, raw)? {
                Ok(table) => table,
                Err(diagnostic) => return Ok(Err(diagnostic)),
            };
            let schema = table.output.clone();
            tables.insert(name.clone(), table);
            schema
        } else {
            match input_schema(name, found) {
                Ok(schema) => schema,
                Err(diagnostic) => return Ok(Err(diagnostic)),
            }
        };
        schemas.insert(name.clone(), schema);
    }
    Ok(Ok((schemas, tables)))
}

/// The segment that reads every column of `name`, a raw table, a seed or a table read in place,
/// of the columns `columns` gives it (MG-REQ-0614). Or the diagnostic of a column no run
/// carries, or of a store that cannot be used.
fn raw_table<'a>(
    context: &Context<'a>,
    project: &ReadProject,
    name: &str,
    columns: &BTreeMap<String, Vec<ResultColumn>>,
    inputs: &RunInputs<'_>,
    raw: &mut Option<SqlCatalog>,
) -> Result<Result<SqlWork<'a>, Box<Diagnostic>>, CliError> {
    // Raw is keyed by the lowercase name.
    let found = columns.get(&name.to_lowercase()).ok_or_else(|| {
        CliError::Internal(format!(
            "raw has no columns of `{name}`, which a step reads"
        ))
    })?;
    let output = match schema(found) {
        Ok(output) => output,
        Err((column, data_type)) => {
            return Ok(Err(uncarried(&format!("`{name}`"), &column, &data_type)));
        }
    };
    let read = [name.to_owned()];
    let (in_place, catalogs) = match attached(context, project, &read, inputs, raw)? {
        Ok(attached) => attached,
        Err(diagnostic) => return Ok(Err(Box::new(diagnostic))),
    };
    let table = name.split_once('.').map_or(name, |(_, table)| table);
    Ok(Ok(SqlWork {
        database: context.database,
        files: context.ports.files,
        // sql: identifiers quoted by quote_identifier
        sql: format!("SELECT * FROM {RAW_ALIAS}.{}", quote_identifier(table)),
        params: Vec::new(),
        macros: Vec::new(),
        inputs: Vec::new(),
        catalogs,
        in_place,
        output,
    }))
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
/// Fails when `model` has no such step.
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

/// The schema of the model `name`, a `.py` step planned or a `.sql` step described.
fn input_schema(name: &str, (columns, schemas): Found<'_>) -> Result<SchemaRef, Box<Diagnostic>> {
    if let Some(found) = schemas.get(name) {
        return Ok(found.clone());
    }
    let found = columns.get(name).map(Vec::as_slice).unwrap_or_default();
    schema(found)
        .map_err(|(column, data_type)| uncarried(&format!("model `{name}`"), &column, &data_type))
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
