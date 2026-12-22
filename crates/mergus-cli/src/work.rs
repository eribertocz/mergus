// size: the works of a run and of a preview are built from the same private pieces
//! The read project mapped onto the runtime's [`Work`]: one [`SqlWork`] per `.sql` model the
//! plan can compute, through `mergus-engine-duckdb`, with each output schema as DuckDB
//! describes it against empty inputs (MG-REQ-0604), and one Polars work per `.py` model
//! ([`crate::polars`]). A model that reads `raw.<table>` gets the raw catalog, attached
//! encrypted and read-only at the snapshot of raw the run takes once after its extractions
//! (MG-REQ-0704, MG-REQ-0515). The bytes the computed steps scan are measured at that
//! snapshot (MG-REQ-0718.2).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use arrow::datatypes::SchemaRef;

use mergus_contracts::generated::mergus_plan_v1::Step as PlanStep;
use mergus_plan::{Numbered, Plan};
use mergus_ports::{Database, Python, ResultColumn};
use mergus_project::{KnownTables, LayoutError, Macros, RunParameters, read_sql_step, sql_schema};
use mergus_runtime::{
    Catalog, InPlace, ModelWork, RAW_ALIAS, RawOffTable, ReadModel, ReadProject, RunInputs,
    SqlCatalog, SqlInput, SqlWork, Work, Zone, measure_raw, raw_catalog, take_raw_snapshot,
    zone_storage,
};
use mergus_security::{ExposeSecret, Reference};

use crate::arrow_types::schema;
use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::in_place::{in_place, read_in_place};
use crate::numbering::{stored_columns, stored_result};
use crate::polars::polars_work;
use crate::run::Ports;

/// The code of a column type a segment cannot hold exactly (MG-REQ-0604).
pub(crate) const UNREPRESENTABLE: &str = "MG-0101";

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
/// under a numbered name, in the order of the plan (MG-REQ-0639). A step `plan` skips has its
/// work too: the plan made after the extractions can compute it (MG-REQ-0704.3). Every model
/// is described before anything executes, a raw input with the columns `inputs` gives it, and
/// its result is stored, carried to the models that read it and published under its stored
/// names. Returns the diagnostics of a model whose schema cannot be described or carried.
///
/// # Errors
///
/// Fails with [`CliError::Internal`], naming what is missing, for a plan the run cannot
/// execute yet, a `.sql` model that reads a `.py` one; and when a port fails.
pub(crate) fn work<'w, 'a: 'w>(
    context: &Context<'a>,
    project: &ReadProject,
    plan: &Plan,
    inputs: &RunInputs<'w>,
) -> Result<Result<Described<'w>, Vec<Diagnostic>>, CliError> {
    let known = KnownTables::new(&project.layout, &project.configuration);
    let macros = macro_texts(context.ports, project)?;
    let mut columns: BTreeMap<String, Vec<ResultColumn>> = inputs.columns().clone();
    let mut schemas: BTreeMap<String, SchemaRef> = BTreeMap::new();
    let mut models: BTreeMap<String, Box<dyn ModelWork + 'w>> = BTreeMap::new();
    let mut raw = None;
    let mut numbered = Vec::new();
    for step in &plan.document().steps {
        let model = model_of(project, step)?;
        if model.options.path.ends_with(".py") {
            let (work, schema) =
                match polars_work(context, project, (model, None), &columns, &schemas)? {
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
        sql.columns = stored_columns(&step.model, &step.model, sql.columns, &mut numbered);
        if !plan.reused(&step.model) {
            let found = (&sql, &columns, macros.clone());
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
/// `columns`, with `macros`: the raw catalog it reads, resolved once into `raw`, and the
/// sources it reads in place.
pub(crate) fn computed<'a>(
    context: &Context<'a>,
    project: &ReadProject,
    model: &ReadModel,
    inputs: &RunInputs<'_>,
    (sql, columns, macros): (&SqlModel, &BTreeMap<String, Vec<ResultColumn>>, Vec<String>),
    raw: &mut Option<SqlCatalog>,
) -> Result<Result<SqlWork<'a>, Diagnostic>, CliError> {
    let off = read_in_place(model, inputs.raw_off());
    let catalogs = match raw_catalogs(context, project, model, &off, raw)? {
        Ok(catalogs) => catalogs,
        Err(diagnostic) => return Ok(Err(diagnostic)),
    };
    let (in_place, catalogs) = match in_place(context.ports, project, model, &off, catalogs)? {
        Ok(attached) => attached,
        Err(diagnostic) => return Ok(Err(diagnostic)),
    };
    Ok(sql_work(context, model, sql, columns, macros)
        .map(|work| SqlWork {
            catalogs,
            in_place,
            ..work
        })
        .map_err(|diagnostic| *diagnostic))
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

/// The catalogs `model` reads directly: raw's when it reads `raw.<table>` other than the
/// tables `off` of sources it reads in place, resolved once into `raw` for the whole run,
/// else none. Returns the diagnostic of a raw catalog that cannot be used.
fn raw_catalogs(
    context: &Context<'_>,
    project: &ReadProject,
    model: &ReadModel,
    off: &[&RawOffTable],
    raw: &mut Option<SqlCatalog>,
) -> Result<Result<Vec<SqlCatalog>, Diagnostic>, CliError> {
    let in_raw = |input: &String| {
        let lower = input.to_lowercase();
        is_raw(input) && !off.iter().any(|table| table.table == lower)
    };
    if !model.inputs.iter().any(in_raw) {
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
    sql: String,
    params: Vec<mergus_ports::SqlValue>,
    /// The names of its run parameters.
    pub(crate) parameters: Vec<String>,
    pub(crate) columns: Vec<ResultColumn>,
}

/// Reads `model` as a step and describes its result against the columns of its inputs:
/// steps already described, and seeds, with their declared columns.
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
        if schemas.contains_key(input) {
            return Err(CliError::Internal(format!(
                "`{path}` reads the Polars model `{input}`, which a SQL segment does not read yet"
            )));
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

/// The diagnostics of `error`, or the failure of its port.
fn layout<T>(error: LayoutError) -> Result<Result<T, Vec<Diagnostic>>, CliError> {
    match error {
        LayoutError::Invalid(errors) => {
            Ok(Err(errors.iter().map(Diagnostic::of_project).collect()))
        }
        other => Err(CliError::Unreadable(other.to_string())),
    }
}

/// The DuckDB work of `model`, whose inputs are the described steps of `columns`.
fn sql_work<'a>(
    context: &Context<'a>,
    model: &ReadModel,
    sql: &SqlModel,
    columns: &BTreeMap<String, Vec<ResultColumn>>,
    macros: Vec<String>,
) -> Result<SqlWork<'a>, Box<Diagnostic>> {
    let carried = |name: &str, found: &[ResultColumn]| {
        schema(found).map_err(|(column, data_type)| {
            Box::new(Diagnostic::of_code(
                UNREPRESENTABLE,
                format!("model `{name}`: column `{column}` has type `{data_type}`, which a run cannot carry"),
            ))
        })
    };
    let mut inputs = Vec::with_capacity(model.inputs.len());
    // A raw table is read from the raw catalog, not from a boundary.
    for input in model.inputs.iter().filter(|input| !is_raw(input)) {
        let found = columns.get(input).map(Vec::as_slice).unwrap_or_default();
        inputs.push(SqlInput {
            name: input.clone(),
            schema: carried(input, found)?,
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
        output: carried(&model.options.name, &sql.columns)?,
    })
}

/// The text of every macro file of the project, each after the macros it calls.
pub(crate) fn macro_texts(
    ports: &Ports<'_>,
    project: &ReadProject,
) -> Result<Vec<String>, CliError> {
    let mut texts = Vec::new();
    let mut done = BTreeSet::new();
    for name in project.macros.macros.keys() {
        load(ports, project, &project.macros, name, &mut done, &mut texts)?;
    }
    Ok(texts)
}

/// Appends the text of macro `name` to `texts`, after the macros it calls.
fn load(
    ports: &Ports<'_>,
    project: &ReadProject,
    macros: &Macros,
    name: &str,
    done: &mut BTreeSet<String>,
    texts: &mut Vec<String>,
) -> Result<(), CliError> {
    let Some(found) = macros.macros.get(name) else {
        return Ok(());
    };
    if !done.insert(name.to_owned()) {
        return Ok(());
    }
    for called in &found.calls {
        load(ports, project, macros, called, done, texts)?;
    }
    let bytes = ports
        .files
        .read(&project.root.join(&found.path))
        .map_err(|error| CliError::Unreadable(error.to_string()))?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    if !texts.contains(&text) {
        texts.push(text);
    }
    Ok(())
}
