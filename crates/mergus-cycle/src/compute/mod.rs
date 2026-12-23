//! The read project mapped onto the [`Work`] of a run: one [`SqlWork`] per `.sql` model the
//! plan can compute, through `mergus-engine-duckdb`, with each output schema as DuckDB
//! describes it against empty inputs (MG-REQ-0604), and one Polars work per `.py` model
//! ([`polars`]). A model that reads `raw.<table>` gets the raw catalog, attached
//! encrypted and read-only at the snapshot of raw the run takes once after its extractions
//! (MG-REQ-0704, MG-REQ-0515). The bytes the computed steps scan are measured at that
//! snapshot (MG-REQ-0718.2).

mod columns;
mod in_place;
mod inputs;
mod numbering;
mod polars;
mod source;
pub(crate) mod stored;
mod uncarried;

use std::collections::BTreeMap;
use std::path::PathBuf;

use arrow::datatypes::SchemaRef;

use mergus_adapter_ducklake::{Catalog, Zone, zone_storage};
use mergus_contracts::generated::mergus_plan_v1::Step as PlanStep;
use mergus_load::{
    RAW_ALIAS, RawOffTable, RunInputs, SqlCatalog, measure_raw, raw_catalog, take_raw_snapshot,
};
use mergus_plan::{Instant, Numbered, Plan, PlanRequest};
use mergus_ports::{Database, Python, ResultColumn, SqlText};
use mergus_project::{
    KnownTables, ReadModel, ReadProject, RunParameters, read_sql_step, sql_schema,
};
use mergus_security::{ExposeSecret, Reference};

pub(crate) use columns::carried;
pub(crate) use inputs::{Tokens, loaded_inputs, raw_tokens, run_inputs};
pub(crate) use numbering::stored_columns;
pub(crate) use polars::{polars_work, python_model, step_parameters, steps_to};
pub use source::attach_source;
pub use uncarried::uncarried_columns;

use crate::{
    CycleError, CyclePorts, InPlace, ModelWork, SqlInput, SqlWork, Stop, Work, find_model,
    secret_diagnostic,
};
use columns::{columns_of, declared, input_schema};
use in_place::{in_place, read_in_place};
use numbering::stored_result;

/// The results already described: the columns of the `.sql` steps, of the raw tables and of the
/// seeds, and the schemas of the `.py` steps, as their results are stored.
pub(crate) type Found<'f> = (
    &'f BTreeMap<String, Vec<ResultColumn>>,
    &'f BTreeMap<String, SchemaRef>,
);

/// What the work of a run needs besides the project.
pub struct WorkContext<'a> {
    /// The ports.
    pub ports: CyclePorts<'a>,
    /// The DuckDB of the works, which spills into the scratch directory.
    pub database: &'a dyn Database,
    /// The Python of the Polars steps, located once per run; `None` without a `.py` model.
    pub python: Option<&'a dyn Python>,
    /// The run's scratch directory, where the Polars steps are planned.
    pub scratch: PathBuf,
    /// The run parameters every step binds (MG-REQ-0603).
    pub parameters: RunParameters,
}

/// The seconds of a day.
const SECONDS_PER_DAY: i64 = 86_400;

/// The run parameters: `run_time` is the instant the run of `request` starts and `run_date`
/// its day, both in UTC (MG-REQ-0603).
#[must_use]
pub fn run_parameters(request: &PlanRequest) -> RunParameters {
    let seconds = request.run_start.map_or(0, Instant::unix_seconds);
    RunParameters {
        run_date: i32::try_from(seconds.div_euclid(SECONDS_PER_DAY)).unwrap_or_default(),
        run_time: seconds.saturating_mul(1_000_000),
        ..RunParameters::default()
    }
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
/// Fails with [`CycleError::Internal`] for a plan that does not fit `project`, and when a port
/// fails.
pub(crate) fn work<'w, 'a: 'w>(
    context: &WorkContext<'a>,
    project: &ReadProject,
    plan: &Plan,
    inputs: &RunInputs<'w>,
    mut schemas: BTreeMap<String, SchemaRef>,
) -> Result<Described<'w>, Stop> {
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
            let (work, schema) = polars_work(
                context,
                project,
                (model, None),
                (&columns, &schemas),
                inputs,
                &mut raw,
            )?;
            let result = work.result();
            let schema = stored_result(&step.model, result, &schema, &mut numbered);
            if !plan.reused(&step.model) {
                models.insert(step.model.clone(), Box::new(work));
            }
            schemas.insert(step.model.clone(), schema);
            continue;
        }
        let mut sql = described(context, &known, project, model, &columns, &schemas)?;
        // The one step of a `.sql` model is named like the model (MG-REQ-0631.2).
        let stored = stored_columns(&step.model, &step.model, sql.columns, &mut numbered);
        sql.columns = carried(model, stored)?;
        if !plan.reused(&step.model) {
            let found = (&sql, (&columns, &schemas), macros.clone());
            let work = computed(context, project, model, inputs, found, &mut raw)?;
            models.insert(step.model.clone(), Box::new(work));
        }
        columns.insert(step.model.clone(), sql.columns);
    }
    Ok(Described {
        models,
        raw,
        columns,
        schemas,
        numbered,
    })
}

impl<'w> Described<'w> {
    /// The work of `plan`, once `inputs` are extracted: the models, and, when a step it
    /// computes reads raw, the bytes these steps scan and the snapshot of raw they read.
    pub(crate) fn of_plan<'a: 'w>(
        self,
        context: &WorkContext<'a>,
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
    context: &WorkContext<'a>,
    project: &ReadProject,
    model: &ReadModel,
    inputs: &RunInputs<'_>,
    (sql, found, macros): (&SqlModel, Found<'_>, Vec<String>),
    raw: &mut Option<SqlCatalog>,
) -> Result<SqlWork<'a>, Stop> {
    let (in_place, catalogs) = attached(context, project, &model.inputs, inputs, raw)?;
    let work = sql_work(context, model, sql, found, macros)?;
    Ok(SqlWork {
        catalogs,
        in_place,
        ..work
    })
}

/// What a segment that reads the tables `read` attaches: the sources of those `inputs` reads in
/// place, and the raw catalog when it reads another table of raw, resolved once into `raw`. Or
/// the diagnostic of a source or a catalog that cannot be used.
pub(crate) fn attached(
    context: &WorkContext<'_>,
    project: &ReadProject,
    read: &[String],
    inputs: &RunInputs<'_>,
    raw: &mut Option<SqlCatalog>,
) -> Result<(InPlace, Vec<SqlCatalog>), Stop> {
    let off = read_in_place(read, inputs.raw_off());
    let catalogs = raw_catalogs(context, project, read, &off, raw)?;
    in_place(&context.ports, project, read, &off, catalogs)
}

/// The model of `step`.
fn model_of<'p>(project: &'p ReadProject, step: &PlanStep) -> Result<&'p ReadModel, CycleError> {
    find_model(project, &step.model)
        .ok_or_else(|| CycleError::Internal(format!("no model `{}`", step.model)))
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
    context: &WorkContext<'_>,
    project: &ReadProject,
    inputs: &[String],
    off: &[&RawOffTable],
    raw: &mut Option<SqlCatalog>,
) -> Result<Vec<SqlCatalog>, Stop> {
    let in_raw = |input: &String| {
        let lower = input.to_lowercase();
        is_raw(input) && !off.iter().any(|table| table.table == lower)
    };
    if !inputs.iter().any(in_raw) {
        return Ok(Vec::new());
    }
    if let Some(found) = raw {
        return Ok(vec![found.clone()]);
    }
    let found = raw_input(context, project)?;
    *raw = Some(found.clone());
    Ok(vec![found])
}

/// The raw catalog of `project`: its raw zone, with the value of its catalog secret for a
/// `cloud` zone, resolved through `mergus-security` (MG-REQ-0515.2).
fn raw_input(context: &WorkContext<'_>, project: &ReadProject) -> Result<SqlCatalog, Stop> {
    let storage = zone_storage(&project.configuration)
        .into_iter()
        .find(|storage| storage.zone == Zone::Raw)
        .ok_or_else(|| CycleError::Internal("the project has no raw zone".to_owned()))?;
    let connection = match &storage.catalog {
        Catalog::Postgres { secret } => {
            let reference = Reference::parse(secret).ok_or_else(|| {
                CycleError::Internal(format!("`{secret}` is not a secret reference"))
            })?;
            let places = context.ports.secrets(&project.root);
            let value = places.resolve(&reference, "raw.catalog");
            Some(value.map_err(|error| secret_diagnostic(&error))?)
        }
        Catalog::DuckDb { .. } | Catalog::Sqlite { .. } => None,
    };
    let connection = connection.as_ref().map(|value| value.expose_secret());
    match raw_catalog(context.ports.files, &storage, &project.root, connection) {
        Ok(catalog) => Ok(SqlCatalog {
            catalog,
            name: storage.catalog.name().to_owned(),
        }),
        Err(error) => Err(Stop::of_coded(error.code(), error.to_string())),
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
    context: &WorkContext<'_>,
    known: &KnownTables,
    project: &ReadProject,
    model: &ReadModel,
    columns: &BTreeMap<String, Vec<ResultColumn>>,
    schemas: &BTreeMap<String, SchemaRef>,
) -> Result<SqlModel, Stop> {
    let path = &model.options.path;
    let mut inputs = BTreeMap::new();
    for input in &model.inputs {
        if let Some(schema) = schemas.get(input) {
            inputs.insert(input.clone(), columns_of(input, schema)?);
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
                CycleError::Internal(format!(
                    "`{path}` reads `{input}`, which raw does not hold: its source is read in place"
                ))
            })?;
        inputs.insert(input.clone(), found.clone());
    }
    let parser = context.ports.sql_parser;
    let step = read_sql_step(path, model.code.as_bytes(), known, parser)?;
    let described = sql_schema(context.database, &step, &inputs)?;
    Ok(SqlModel {
        params: step.bind(&context.parameters),
        parameters: step.parameters,
        sql: step.sql,
        columns: described,
    })
}

/// The DuckDB work of `model`, whose inputs are the described steps of `columns` and the
/// planned ones of `schemas`.
fn sql_work<'a>(
    context: &WorkContext<'a>,
    model: &ReadModel,
    sql: &SqlModel,
    found: Found<'_>,
    macros: Vec<String>,
) -> Result<SqlWork<'a>, Stop> {
    let mut inputs = Vec::with_capacity(model.inputs.len());
    // A raw table is read from the raw catalog, not from a boundary.
    for input in model.inputs.iter().filter(|input| !is_raw(input)) {
        let schema = input_schema(input, found)?;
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

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn mg_req_0603_the_run_parameters_are_the_start_of_the_run() {
        let mut request = PlanRequest::new("0.5.0", "staging", BTreeSet::new());
        request.run_start = Instant::from_unix_seconds(20_809 * SECONDS_PER_DAY + 3_723);
        let values = run_parameters(&request);
        assert_eq!(values.run_date, 20_809);
        assert_eq!(values.run_time, (20_809 * 86_400 + 3_723) * 1_000_000);
    }
}
