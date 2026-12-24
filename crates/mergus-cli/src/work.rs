// size: the works of a run and of a preview are built from the same private pieces
//! The read project mapped onto the runtime's [`Work`]: one [`SqlWork`] per `.sql` model the
//! plan can compute, through `mergus-engine-duckdb`, with each output schema as DuckDB
//! describes it against empty inputs (MG-REQ-0604), and one Polars work per `.py` model
//! ([`crate::polars`]). A model that reads `raw.<table>` gets the raw catalog, attached
//! encrypted and read-only at the snapshot of raw the run takes once after its extractions
//! (MG-REQ-0704, MG-REQ-0515). The bytes the computed steps scan are measured at that
//! snapshot (MG-REQ-0718.2).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use arrow::datatypes::{Field, Schema, SchemaRef};
use mergus_adapter_ducklake::{Catalog, Zone, zone_storage};
use mergus_engine_duckdb::column_type;
use mergus_load::{
    RAW_ALIAS, RawOffTable, RunInputs, SqlCatalog, measure_raw, raw_catalog, take_raw_snapshot,
};

use mergus_contracts::generated::mergus_plan_v1::Step as PlanStep;
use mergus_cycle::{InPlace, ModelWork, SqlInput, SqlWork, Work};
use mergus_plan::{Numbered, Plan};
use mergus_ports::{Database, Python, ResultColumn, SqlText};
use mergus_project::{
    KnownTables, LayoutError, ReadModel, ReadProject, RunParameters, read_sql_step, sql_schema,
};
use mergus_security::{ExposeSecret, Reference};

use crate::arrow_types::{carried, schema};
use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::in_place::{in_place, read_in_place};
use crate::numbering::{stored_columns, stored_result};
use crate::polars::polars_work;
use crate::run::Ports;

/// The code of a column a segment cannot hold exactly: one of raw, or one Polars gives
/// (MG-REQ-0604).
const UNREPRESENTABLE: &str = "MG-0101";

/// The results already described: the columns of the `.sql` steps, of the raw tables and of the
/// seeds, and the schemas of the `.py` steps, as their results are stored.
pub(crate) type Found<'f> = (
    &'f BTreeMap<String, Vec<ResultColumn>>,
    &'f BTreeMap<String, SchemaRef>,
);

/// What the work of a run needs besides the project.
pub(crate) struct Context<'a> {
    pub(crate) ports: &'a Ports<'a>,
    pub(crate) database: &'a dyn Database,
    /// The Python of the Polars steps, located once per run; `None` without a `.py` model.
    pub(crate) python: Option<&'a dyn Python>,
    /// The run's scratch directory, where the Polars steps are planned.
    pub(crate) scratch: PathBuf,
    /// The run parameters every step binds (MG-REQ-0603).
    pub(crate) parameters: RunParameters,
}

/// The works of the models of a run, described once, before anything is extracted.
pub(crate) struct Described<'w> {
    /// The work of each model the run can compute.
    pub(crate) models: BTreeMap<String, Box<dyn ModelWork + 'w>>,
    /// The raw catalog the models read, when one does.
    pub(crate) raw: Option<SqlCatalog>,
    /// The columns of the result of each `.sql` model, and of each raw table and seed.
    pub(crate) columns: BTreeMap<String, Vec<ResultColumn>>,
    /// The schema of the result of each `.py` model.
    pub(crate) schemas: BTreeMap<String, SchemaRef>,
    /// The columns of the models' results stored under a numbered name.
    pub(crate) numbered: Vec<Numbered>,
}

// size: one walk over the plan: each model described with the columns of those before it
/// The work of every step of `plan` that is not reused from another environment, whose raw
/// tables and seeds `inputs` extracts first, and the columns of the models' results stored
/// under a numbered name, in the order of the plan (MG-REQ-0639). `schemas` are those of the
/// results of the models the plan reads and leaves out (MG-REQ-0717.1). A step `plan` skips has its
/// work too: the plan made after the extractions can compute it (MG-REQ-0704.3). Every model
/// is described before anything executes, a raw input with the columns `inputs` gives it, and
/// its result is stored, carried to the models that read it and published under its stored
/// names. Returns the diagnostics of a model whose schema cannot be described or carried.
///
/// # Errors
///
/// Fails with [`CliError::Internal`] for a plan that does not fit `project`, and when a port
/// fails.
pub(crate) fn work<'w, 'a: 'w>(
    context: &Context<'a>,
    project: &ReadProject,
    plan: &Plan,
    inputs: &RunInputs<'w>,
    mut schemas: BTreeMap<String, SchemaRef>,
) -> Result<Result<Described<'w>, Vec<Diagnostic>>, CliError> {
    let known = project.known();
    let macros = project.macros.texts();
    let mut columns: BTreeMap<String, Vec<ResultColumn>> = inputs.columns().clone();
    // A seed has its declared columns, whatever its table of raw has more.
    for seed in &project.seeds.seeds {
        if let Some(found) = columns.get_mut(&seed.table().to_lowercase()) {
            found.clone_from(&seed.columns);
        }
    }
    let mut models: BTreeMap<String, Box<dyn ModelWork + 'w>> = BTreeMap::new();
    let mut raw = None;
    let mut numbered = Vec::new();
    for step in &plan.document().steps {
        let model = model_of(project, step)?;
        if model.options.path.ends_with(".py") {
            let (work, schema) = match polars_work(
                context,
                project,
                (model, None),
                (&columns, &schemas),
                inputs,
                &mut raw,
            )? {
                Ok(planned) => planned,
                Err(diagnostics) => return Ok(Err(diagnostics)),
            };
            let result = work.result();
            let schema = stored_result(&step.model, result, &schema, &mut numbered);
            if !plan.reused(&step.model) {
                models.insert(step.model.clone(), Box::new(work));
            }
            schemas.insert(step.model.clone(), schema);
            continue;
        }
        let mut sql = match described(context, &known, project, model, &columns, &schemas)? {
            Ok(described) => described,
            Err(diagnostics) => return Ok(Err(diagnostics)),
        };
        // The one step of a `.sql` model is named like the model (MG-REQ-0631.2).
        let stored = stored_columns(&step.model, &step.model, sql.columns, &mut numbered);
        sql.columns = match carried(model, stored) {
            Ok(columns) => columns,
            Err(diagnostics) => return Ok(Err(diagnostics)),
        };
        if !plan.reused(&step.model) {
            let found = (&sql, (&columns, &schemas), macros.clone());
            let work = match computed(context, project, model, inputs, found, &mut raw)? {
                Ok(work) => work,
                Err(diagnostic) => return Ok(Err(vec![diagnostic])),
            };
            models.insert(step.model.clone(), Box::new(work));
        }
        columns.insert(step.model.clone(), sql.columns);
    }
    Ok(Ok(Described {
        models,
        raw,
        columns,
        schemas,
        numbered,
    }))
}

impl<'w> Described<'w> {
    /// The work of `plan`, once `inputs` are extracted: the models, and, when a step it
    /// computes reads raw, the bytes these steps scan and the snapshot of raw they read.
    pub(crate) fn of_plan<'a: 'w>(
        self,
        context: &Context<'a>,
        plan: &Plan,
        inputs: &RunInputs<'w>,
    ) -> Work<'w> {
        let scanned = inputs.scanned(plan);
        let raw = self.raw.filter(|_| !scanned.is_empty());
        Work {
            extractions: Vec::new(),
            bytes_scanned: raw
                .clone()
                .map(|raw| measure_raw(context.database, raw, scanned)),
            raw_snapshot: raw.map(|raw| take_raw_snapshot(context.database, raw)),
            models: self.models,
        }
    }
}

/// The DuckDB work of the `.sql` model `model`, described as `sql` against
/// `columns` and `schemas`, with `macros`: the raw catalog it reads, resolved once into `raw`,
/// and the sources it reads in place.
pub(crate) fn computed<'a>(
    context: &Context<'a>,
    project: &ReadProject,
    model: &ReadModel,
    inputs: &RunInputs<'_>,
    (sql, found, macros): (&SqlModel, Found<'_>, Vec<String>),
    raw: &mut Option<SqlCatalog>,
) -> Result<Result<SqlWork<'a>, Diagnostic>, CliError> {
    let (in_place, catalogs) = match attached(context, project, &model.inputs, inputs, raw)? {
        Ok(attached) => attached,
        Err(diagnostic) => return Ok(Err(diagnostic)),
    };
    Ok(Ok(SqlWork {
        catalogs,
        in_place,
        ..sql_work(context, model, sql, found, macros)?
    }))
}

/// What a segment that reads the tables `read` attaches: the sources of those `inputs` reads in
/// place, and the raw catalog when it reads another table of raw, resolved once into `raw`. Or
/// the diagnostic of a source or a catalog that cannot be used.
pub(crate) fn attached(
    context: &Context<'_>,
    project: &ReadProject,
    read: &[String],
    inputs: &RunInputs<'_>,
    raw: &mut Option<SqlCatalog>,
) -> Result<Result<(InPlace, Vec<SqlCatalog>), Diagnostic>, CliError> {
    let off = read_in_place(read, inputs.raw_off());
    let catalogs = match raw_catalogs(context, project, read, &off, raw)? {
        Ok(catalogs) => catalogs,
        Err(diagnostic) => return Ok(Err(diagnostic)),
    };
    in_place(context.ports, project, read, &off, catalogs)
}

/// The model of `step`.
fn model_of<'p>(project: &'p ReadProject, step: &PlanStep) -> Result<&'p ReadModel, CliError> {
    project
        .models
        .iter()
        .find(|model| model.options.name == step.model)
        .ok_or_else(|| CliError::Internal(format!("no model `{}`", step.model)))
}

/// Whether the reference `input` names a table of raw.
pub(crate) fn is_raw(input: &str) -> bool {
    input
        .split_once('.')
        .is_some_and(|(schema, _)| schema.eq_ignore_ascii_case(RAW_ALIAS))
}

/// The catalogs a segment that reads `inputs` reads directly: raw's when it reads
/// `raw.<table>` other than the tables `off` of sources it reads in place, resolved once into `raw` for the whole run,
/// else none. Returns the diagnostic of a raw catalog that cannot be used.
fn raw_catalogs(
    context: &Context<'_>,
    project: &ReadProject,
    inputs: &[String],
    off: &[&RawOffTable],
    raw: &mut Option<SqlCatalog>,
) -> Result<Result<Vec<SqlCatalog>, Diagnostic>, CliError> {
    let in_raw = |input: &String| {
        let lower = input.to_lowercase();
        is_raw(input) && !off.iter().any(|table| table.table == lower)
    };
    if !inputs.iter().any(in_raw) {
        return Ok(Ok(Vec::new()));
    }
    if let Some(found) = raw {
        return Ok(Ok(vec![found.clone()]));
    }
    let found = match raw_input(context, project)? {
        Ok(found) => found,
        Err(diagnostic) => return Ok(Err(diagnostic)),
    };
    *raw = Some(found.clone());
    Ok(Ok(vec![found]))
}

/// The raw catalog of `project`: its raw zone, with the value of its catalog secret for a
/// `cloud` zone, resolved through `mergus-security` (MG-REQ-0515.2).
pub(crate) fn raw_input(
    context: &Context<'_>,
    project: &ReadProject,
) -> Result<Result<SqlCatalog, Diagnostic>, CliError> {
    let storage = zone_storage(&project.configuration)
        .into_iter()
        .find(|storage| storage.zone == Zone::Raw)
        .ok_or_else(|| CliError::Internal("the project has no raw zone".to_owned()))?;
    let connection = match &storage.catalog {
        Catalog::Postgres { secret } => {
            let reference = Reference::parse(secret).ok_or_else(|| {
                CliError::Internal(format!("`{secret}` is not a secret reference"))
            })?;
            let places = context.ports.secrets(&project.root);
            match places.resolve(&reference, "raw.catalog") {
                Ok(value) => Some(value),
                Err(error) => return Ok(Err(Diagnostic::of_secret(&error))),
            }
        }
        Catalog::DuckDb { .. } | Catalog::Sqlite { .. } => None,
    };
    let connection = connection.as_ref().map(|value| value.expose_secret());
    match raw_catalog(context.ports.files, &storage, &project.root, connection) {
        Ok(catalog) => Ok(Ok(SqlCatalog {
            catalog,
            name: storage.catalog.name().to_owned(),
        })),
        Err(error) => match error.code() {
            Some(code) => Ok(Err(Diagnostic::of_code(code, error.to_string()))),
            None => Err(CliError::Internal(error.to_string())),
        },
    }
}

/// A `.sql` model read as a step, with the columns of its result.
pub(crate) struct SqlModel {
    sql: SqlText,
    params: Vec<mergus_ports::SqlValue>,
    /// The names of the parameters it reads, of the project and of the run.
    pub(crate) parameters: Vec<String>,
    pub(crate) columns: Vec<ResultColumn>,
}

/// Reads `model` as a step and describes its result against the columns of its inputs:
/// steps already described, those of Polars with the DuckDB types that hold their results
/// exactly, and seeds, with their declared columns. Returns the diagnostic of an input DuckDB
/// has no such type for.
pub(crate) fn described(
    context: &Context<'_>,
    known: &KnownTables,
    project: &ReadProject,
    model: &ReadModel,
    columns: &BTreeMap<String, Vec<ResultColumn>>,
    schemas: &BTreeMap<String, SchemaRef>,
) -> Result<Result<SqlModel, Vec<Diagnostic>>, CliError> {
    let path = &model.options.path;
    let mut inputs = BTreeMap::new();
    for input in &model.inputs {
        if let Some(schema) = schemas.get(input) {
            match columns_of(input, schema) {
                Ok(found) => inputs.insert(input.clone(), found),
                Err(diagnostic) => return Ok(Err(vec![*diagnostic])),
            };
            continue;
        }
        let seed = project
            .seeds
            .seeds
            .iter()
            .find(|seed| seed.table() == *input);
        let found = columns
            .get(input)
            .or_else(|| seed.map(|seed| &seed.columns))
            .ok_or_else(|| {
                CliError::Internal(format!(
                    "`{path}` reads `{input}`, which raw does not hold: its source is read in place"
                ))
            })?;
        inputs.insert(input.clone(), found.clone());
    }
    let parser = context.ports.sql_parser;
    let step = match read_sql_step(path, model.code.as_bytes(), known, parser) {
        Ok(step) => step,
        Err(error) => return layout(error),
    };
    let described = match sql_schema(context.database, &step, &inputs) {
        Ok(described) => described,
        Err(error) => return layout(error),
    };
    Ok(Ok(SqlModel {
        params: step.bind(&context.parameters),
        parameters: step.parameters,
        sql: step.sql,
        columns: described,
    }))
}

/// The columns of `schema`, the stored result of the Polars model `name`, as DuckDB holds them.
fn columns_of(name: &str, schema: &Schema) -> Result<Vec<ResultColumn>, Box<Diagnostic>> {
    let column = |field: &Arc<Field>| {
        let data_type = field.data_type();
        column_type(data_type)
            .map(|data_type| ResultColumn {
                name: field.name().clone(),
                data_type: data_type.into(),
            })
            .map_err(|_| uncarried(&format!("model `{name}`"), field.name(), data_type))
    };
    schema.fields().iter().map(column).collect()
}

/// The diagnostic of the column `column` of `owner`, of a type a segment cannot hold exactly.
pub(crate) fn uncarried(
    owner: &str,
    column: &str,
    data_type: &dyn std::fmt::Display,
) -> Box<Diagnostic> {
    Box::new(Diagnostic::of_code(
        UNREPRESENTABLE,
        format!("{owner}: column `{column}` has type `{data_type}`, which a run cannot carry"),
    ))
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

/// The DuckDB work of `model`, whose inputs are the described steps of `columns` and the
/// planned ones of `schemas`.
fn sql_work<'a>(
    context: &Context<'a>,
    model: &ReadModel,
    sql: &SqlModel,
    (columns, schemas): Found<'_>,
    macros: Vec<String>,
) -> Result<SqlWork<'a>, CliError> {
    let declared = |name: &str, found: &[ResultColumn]| {
        schema(found).map_err(|(column, data_type)| {
            CliError::Internal(format!(
                "column `{column}` of `{name}` has type `{data_type}`, which no check refused"
            ))
        })
    };
    let mut inputs = Vec::with_capacity(model.inputs.len());
    // A raw table is read from the raw catalog, not from a boundary.
    for input in model.inputs.iter().filter(|input| !is_raw(input)) {
        let schema = match schemas.get(input) {
            Some(planned) => planned.clone(),
            None => declared(
                input,
                columns.get(input).map(Vec::as_slice).unwrap_or_default(),
            )?,
        };
        inputs.push(SqlInput {
            name: input.clone(),
            schema,
            boundary: None,
        });
    }
    Ok(SqlWork {
        database: context.database,
        files: context.ports.files,
        sql: sql.sql.clone(),
        params: sql.params.clone(),
        macros,
        catalogs: Vec::new(),
        in_place: InPlace::default(),
        inputs,
        output: declared(&model.options.name, &sql.columns)?,
    })
}
